//! The windows and the clipboard a headless run delivers to (`vf_output::desk`), moved and read by an agent.

use crate::commands::AppError;
use crate::core::get;
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;
use tauri::AppHandle;
use vf_output::desk::{Content, window};

#[derive(Deserialize)]
struct Win {
    id: String,
    app: Option<String>,
    /// The process behind it, for the names of its project.
    pid: Option<u32>,
}

/// Everything is optional; what is left out stays as it is.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    /// The window in front from now on. `main` writes to `delivered.txt`, any other to `delivered.<id>.txt`.
    focus: Option<Win>,
    /// Windows read a paste this late. More than 1500 is a window that hangs, 0 is normal again.
    late_ms: Option<u64>,
    /// After this many more pastes the focus goes to the window `other`.
    move_after: Option<usize>,
    /// Another app copies this.
    copy: Option<String>,
}

/// Changes the desktop and says how it is then: the window in front, the text on the clipboard, and what each paste so
/// far went to, with its length in characters.
pub fn change(app: &AppHandle, change: Change) -> Result<Value, AppError> {
    let core = get(app);
    let desk =
        core.output.desk().ok_or_else(|| AppError::new("unsupported", "only a headless run has this desktop"))?;
    Ok(desk.with(|s| {
        if let Some(w) = change.focus {
            s.focus = Some(vf_output::Window { pid: w.pid, ..window(&w.id, w.app.as_deref()) });
        }
        if let Some(ms) = change.late_ms {
            s.late = (ms > 0).then(|| Duration::from_millis(ms));
        }
        if let Some(n) = change.move_after {
            s.move_after = Some((s.pastes.len() + n, window("other", None)));
        }
        if let Some(text) = &change.copy {
            s.other_app_copies(text);
        }
        let clipboard = s.clipboard.as_ref().and_then(|c| if let Content::Text(t) = c { Some(t) } else { None });
        let pastes: Vec<_> = s.pastes.iter().map(|p| json!([p.window, p.text.chars().count()])).collect();
        json!({ "focus": s.focus.as_ref().map(|w| &w.id), "clipboard": clipboard, "pastes": pastes })
    }))
}
