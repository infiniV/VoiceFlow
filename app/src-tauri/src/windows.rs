//! Without an overlay surface (`OverlayMethod::None`) the overlay is never created: a normal toplevel would take
//! focus from the paste target.

use crate::core::Core;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use vf_core::{OverlayMethod, Phase};

pub const DASHBOARD: &str = "dashboard";
/// The dashboard's type is sized for a laptop panel; most desktop windows read better a step larger.
const DASHBOARD_ZOOM: f64 = 1.15;
pub const OVERLAY: &str = "overlay";
const OVERLAY_IDLE: Duration = Duration::from_secs(30);

static IDLE_GEN: AtomicU64 = AtomicU64::new(0);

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
    WebviewWindowBuilder::new(app, DASHBOARD, WebviewUrl::App(url.into()))
        .title("VoiceFlow")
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

pub fn on_phase(core: &Core, phase: &Phase) {
    if crate::core::headless() || core.caps.overlay == OverlayMethod::None || !core.settings().ui.overlay {
        return;
    }
    let app = core.app.clone();
    let generation = IDLE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    if matches!(phase, Phase::Idle) {
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(OVERLAY_IDLE).await;
            if IDLE_GEN.load(Ordering::SeqCst) == generation {
                let a = app.clone();
                let _ = app.run_on_main_thread(move || {
                    if let Some(w) = a.get_webview_window(OVERLAY) {
                        log::info!("overlay idle for 30 s, destroying it");
                        let _ = w.destroy();
                    }
                });
            }
        });
        return;
    }
    if matches!(phase, Phase::Recording { .. }) {
        let a = app.clone();
        let _ = app.run_on_main_thread(move || {
            if a.get_webview_window(OVERLAY).is_none()
                && let Err(e) = create_overlay(&a)
            {
                log::error!("overlay: {e:#}");
            }
        });
    }
}

fn create_overlay(app: &AppHandle) -> anyhow::Result<()> {
    let w = WebviewWindowBuilder::new(app, OVERLAY, WebviewUrl::App("overlay.html".into()))
        .title("VoiceFlow overlay")
        .inner_size(320.0, 72.0)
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
    log::info!("overlay created");
    Ok(())
}
