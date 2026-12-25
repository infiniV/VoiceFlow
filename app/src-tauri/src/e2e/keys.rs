//! A fake hotkey backend for headless runs: `e2e call hotkey` presses and releases keys, and they go through the same
//! watchdog, key tracker and reducer as a desktop's. The file sink asks [`any_down`] before a paste, so a paste sent
//! while a key is down shows up as an escape code.

use crate::commands::AppError;
use crate::core::{Core, get, handle_keys, lock};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use tauri::AppHandle;
use tokio::sync::mpsc;
use vf_input::{Action, HotkeyEvent, Watchdog};

static KEYS: OnceLock<mpsc::UnboundedSender<HotkeyEvent>> = OnceLock::new();
static DOWN: Mutex<Option<HashSet<Action>>> = Mutex::new(None);

pub fn start(core: &Arc<Core>) {
    let (raw_tx, raw_rx) = mpsc::unbounded_channel();
    let (tx, rx) = mpsc::channel(32);
    if KEYS.set(raw_tx).is_ok() {
        tauri::async_runtime::spawn(vf_input::pump(raw_rx, tx, Watchdog::new(None)));
        tauri::async_runtime::spawn(handle_keys(core.clone(), rx));
    }
}

pub fn any_down() -> bool {
    lock(&DOWN).as_ref().is_some_and(|d| !d.is_empty())
}

/// With `VOICEFLOW_HEARS_ITSELF` the desktop reports the app's own paste keys as the talk key, as every desktop does that
/// can't tell them from the keyboard's. Call it while they are down.
pub fn echo_paste() {
    if std::env::var_os("VOICEFLOW_HEARS_ITSELF").is_some()
        && let Some(tx) = KEYS.get()
    {
        for ev in [HotkeyEvent::Pressed(Action::Hold), HotkeyEvent::Released(Action::Hold)] {
            tx.send(ev).ok();
        }
    }
}

/// Moves a key. `heard: false` moves it without telling the app, like a compositor that drops the release. `audio` is
/// the WAV the take this press starts will read.
pub fn inject(
    app: &AppHandle,
    action: String,
    down: bool,
    heard: bool,
    audio: Option<PathBuf>,
) -> Result<(), AppError> {
    let action = Action::from_id(&action).ok_or_else(|| AppError::new("bad_args", format!("action: {action}")))?;
    if let Some(path) = audio {
        *lock(&get(app).pending_audio) = Some(path);
    }
    let mut keys = lock(&DOWN);
    let keys = keys.get_or_insert_default();
    if down {
        keys.insert(action)
    } else {
        keys.remove(&action)
    };
    if heard && let Some(tx) = KEYS.get() {
        let ev = if down { HotkeyEvent::Pressed(action) } else { HotkeyEvent::Released(action) };
        tx.send(ev).map_err(|e| AppError::new("internal", e.to_string()))?;
    }
    Ok(())
}
