//! Lazy windows: created on open, destroyed on close (research 03 §9.4).

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

pub const DASHBOARD: &str = "dashboard";

pub fn open_dashboard(app: &AppHandle, route: &str) -> tauri::Result<()> {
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
        .build()?;
    Ok(())
}
