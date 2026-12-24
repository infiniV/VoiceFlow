//! Without an overlay surface (`OverlayMethod::None`) the overlay is never created: a normal toplevel would take
//! focus from the paste target.

use crate::core::Core;
use crate::events::CapabilitiesEvent;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_specta::Event;
use vf_core::{OverlayMethod, Phase, Profile, ProfileKind};

pub const DASHBOARD: &str = "dashboard";
/// The dashboard's type is sized for a laptop panel; most desktop windows read better a step larger.
const DASHBOARD_ZOOM: f64 = 1.15;
pub const OVERLAY: &str = "overlay";
/// Room for the widest card and its shadow. `scripts/pill-check.mjs` draws every state at this size.
const OVERLAY_SIZE: (f64, f64) = (400.0, 104.0);

/// Both windows share one webview folder. A test keeps it with the rest of its data.
fn window<'a>(app: &'a AppHandle, label: &str, url: String) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    let w = WebviewWindowBuilder::new(app, label, WebviewUrl::App(url.into()));
    match Profile::current() {
        p if p.kind == ProfileKind::Test => w.data_directory(p.data_dir.join("webview")),
        _ => w,
    }
}

pub fn open_dashboard(app: &AppHandle, route: &str) -> tauri::Result<()> {
    if crate::core::headless() {
        log::info!("headless: not opening the dashboard ({route:?})");
        return Ok(());
    }
    if let Some(w) = app.get_webview_window(DASHBOARD) {
        if !route.is_empty() {
            w.eval(format!("location.hash = {}", serde_json::to_string(route).unwrap_or_default()))?;
        }
        w.unminimize()?;
        w.show()?;
        return w.set_focus();
    }
    let url = if route.is_empty() { "index.html".to_string() } else { format!("index.html#{route}") };
    window(app, DASHBOARD, url)
        .title(Profile::current().name)
        .inner_size(1120.0, 760.0)
        .min_inner_size(820.0, 560.0)
        .zoom_hotkeys_enabled(true)
        .build()?
        .set_zoom(DASHBOARD_ZOOM)?;
    Ok(())
}

/// Opens the dashboard on `#/fix`, on the main thread (hotkeys and tray call from elsewhere).
pub fn open_fix_last(app: &AppHandle) {
    let a = app.clone();
    if let Err(e) = app.run_on_main_thread(move || {
        if let Err(e) = open_dashboard(&a, "/fix") {
            log::warn!("open fix-last: {e}");
        }
    }) {
        log::warn!("open fix-last: {e}");
    }
}

/// The overlay window lives from startup until `ui.overlay` is turned off; phases only change what the page shows.
/// Creating it on a press is too late: the webview misses that press's `Recording` event (bug: pill missing on the
/// first press after the old 30 s idle teardown).
fn overlay_wanted(core: &Core) -> bool {
    !crate::core::headless()
        && !NO_OVERLAY.load(Ordering::Relaxed)
        && core.caps.overlay != OverlayMethod::None
        && core.settings().ui.overlay
}

/// The desktop promised a pill and then refused it. It is not tried again on every take, and nobody is told it works.
static NO_OVERLAY: AtomicBool = AtomicBool::new(false);

/// What this desktop can do, as far as the overlay has shown.
pub fn shown_caps(core: &Core) -> vf_core::Capabilities {
    let mut caps = core.caps.clone();
    if NO_OVERLAY.load(Ordering::Relaxed) {
        caps.overlay = OverlayMethod::None;
    }
    caps
}

#[derive(Debug, PartialEq, Eq)]
enum OverlayAction {
    Create,
    Destroy,
    Keep,
}

fn overlay_action(wanted: bool, exists: bool) -> OverlayAction {
    match (wanted, exists) {
        (true, false) => OverlayAction::Create,
        (false, true) => OverlayAction::Destroy,
        _ => OverlayAction::Keep,
    }
}

/// Creates or destroys the overlay to match settings and capabilities. Idempotent; call at startup, on a settings
/// change and on every phase (a cheap check once the window exists).
pub fn sync_overlay(core: &Core) {
    let wanted = overlay_wanted(core);
    let a = core.app.clone();
    let _ =
        core.app.run_on_main_thread(move || match overlay_action(wanted, a.get_webview_window(OVERLAY).is_some()) {
            OverlayAction::Create => match create_overlay(&a) {
                Ok(()) => log::info!("overlay created t_ms={}", crate::core::since_start_ms()),
                Err(e) => {
                    log::error!("overlay: {e:#}");
                    // Half made, it would count as there, and could take the focus.
                    if let Some(w) = a.get_webview_window(OVERLAY) {
                        let _ = w.destroy();
                    }
                    NO_OVERLAY.store(true, Ordering::Relaxed);
                    // Not here: a report asks other programs, and this is the main thread.
                    let a = a.clone();
                    std::thread::spawn(move || {
                        CapabilitiesEvent(crate::core::get(&a).report()).emit(&a).ok();
                    });
                }
            },
            OverlayAction::Destroy => {
                if let Some(w) = a.get_webview_window(OVERLAY) {
                    log::info!("overlay turned off, destroying it");
                    let _ = w.destroy();
                }
            }
            OverlayAction::Keep => {}
        });
}

pub fn on_phase(core: &Core, phase: &Phase) {
    if !matches!(phase, Phase::Idle) {
        sync_overlay(core);
    }
    crate::pill::on_phase(core, phase);
}

fn create_overlay(app: &AppHandle) -> anyhow::Result<()> {
    let w = window(app, OVERLAY, "overlay.html".into())
        .title(format!("{} overlay", Profile::current().name))
        .inner_size(OVERLAY_SIZE.0, OVERLAY_SIZE.1)
        .decorations(false)
        .transparent(true)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .visible(false)
        .build()?;
    #[cfg(all(target_os = "linux", feature = "layer-shell"))]
    {
        let gtk = w.gtk_window()?;
        vf_platform::overlay::style_linux(&gtk, None)?;
    }
    #[cfg(target_os = "windows")]
    vf_platform::overlay::style_windows(w.hwnd()?.0 as isize)?;
    #[cfg(target_os = "macos")]
    vf_platform::overlay::style_macos(w.ns_window()?)?;
    w.show()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_follows_settings_not_phases() {
        assert_eq!(overlay_action(true, false), OverlayAction::Create);
        assert_eq!(overlay_action(true, true), OverlayAction::Keep, "an idle overlay is kept, never torn down");
        assert_eq!(overlay_action(false, true), OverlayAction::Destroy);
        assert_eq!(overlay_action(false, false), OverlayAction::Keep);
    }
}
