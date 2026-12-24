use tauri::AppHandle;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use vf_core::Phase;

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open VoiceFlow", true, None::<&str>)?;
    let fix_last = MenuItem::with_id(app, "fix-last", "Fix last dictation", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &fix_last, &quit])?;
    let mut tray = TrayIconBuilder::with_id("main").tooltip("VoiceFlow").menu(&menu).on_menu_event(|app, event| {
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
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

pub fn set_phase(app: &AppHandle, phase: &Phase) {
    let text = match phase {
        Phase::Idle => "VoiceFlow",
        Phase::Starting { .. } => "VoiceFlow: starting",
        Phase::Recording { .. } => "VoiceFlow: recording",
        Phase::Transcribing { .. } => "VoiceFlow: transcribing",
        Phase::Cleaning { .. } => "VoiceFlow: cleaning up",
        Phase::Delivering { .. } => "VoiceFlow: pasting",
    };
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(text));
    }
}
