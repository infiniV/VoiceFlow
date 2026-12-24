use tauri::AppHandle;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use vf_core::{Phase, Profile, ProfileKind};

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let name = Profile::current().name;
    let open = MenuItem::with_id(app, "open", format!("Open {name}"), true, None::<&str>)?;
    let fix_last = MenuItem::with_id(app, "fix-last", "Fix last dictation", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &fix_last, &quit])?;
    let mut tray = TrayIconBuilder::with_id("main").tooltip(name).menu(&menu).on_menu_event(|app, event| {
        match event.id().as_ref() {
            "open" => {
                if let Err(e) = crate::windows::open_dashboard(app, "") {
                    log::error!("open dashboard: {e}");
                }
            }
            "fix-last" => crate::windows::open_fix_last(app),
            "quit" => app.exit(0),
            _ => {}
        }
    });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(if Profile::current().kind == ProfileKind::Release { icon.clone() } else { tinted(icon) });
    }
    tray.build(app)?;
    Ok(())
}

/// The icon in orange, so a build from a checkout is not taken for the installed VoiceFlow.
fn tinted(icon: &Image<'_>) -> Image<'static> {
    let mut rgba = icon.rgba().to_vec();
    for px in rgba.as_chunks_mut::<4>().0 {
        px[..3].copy_from_slice(&[0xe8, 0x7b, 0x1c]);
    }
    Image::new_owned(rgba, icon.width(), icon.height())
}

pub fn set_phase(app: &AppHandle, phase: &Phase) {
    let now = match phase {
        Phase::Idle => "",
        Phase::Starting { .. } => ": starting",
        Phase::Recording { .. } => ": recording",
        Phase::Transcribing { .. } => ": transcribing",
        Phase::Cleaning { .. } => ": cleaning up",
        Phase::Delivering { .. } => ": pasting",
    };
    let text = format!("{}{now}", Profile::current().name);
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(text));
    }
}
