//! Agent test mode (cargo feature `e2e`). Everything an agent needs to drive one instance without a screen:
//! per-data-dir isolation, a control socket, an events log, a file output sink and file-backed capture.
//!
//! Layout under `$VOICEFLOW_DATA_DIR/e2e/` (see [`E2eDir`]): `control.sock`, `events.jsonl`, `delivered.txt`,
//! `instance.json`.

pub mod control;
pub mod desktop;
pub mod events;
pub mod faults;
pub mod keys;
pub mod mic;
pub mod source;

use crate::commands::{self, AppError};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use tauri::AppHandle;

/// The files one e2e instance owns, all keyed by its data dir.
pub struct E2eDir(pub PathBuf);

impl E2eDir {
    pub fn of(data_dir: &Path) -> E2eDir {
        E2eDir(data_dir.join("e2e"))
    }
    pub fn current() -> E2eDir {
        E2eDir::of(&crate::core::data_dir())
    }
    pub fn socket(&self) -> PathBuf {
        self.0.join("control.sock")
    }
    pub fn events(&self) -> PathBuf {
        self.0.join("events.jsonl")
    }
    pub fn sink(&self) -> PathBuf {
        self.0.join("delivered.txt")
    }
    pub fn instance(&self) -> PathBuf {
        self.0.join("instance.json")
    }
}

/// The single-instance D-Bus id: the app id when `VOICEFLOW_DATA_DIR` is unset, else the app id plus a hash of the
/// data dir, so a test instance never answers (or steals) the real app's `io.github.infiniv.VoiceFlow.SingleInstance`.
pub fn dbus_id(data_dir_override: Option<&Path>) -> String {
    match data_dir_override {
        None => vf_input::APP_ID.to_string(),
        Some(dir) => format!("{}.e2e_{:016x}", vf_input::APP_ID, fnv1a(dir.to_string_lossy().as_bytes())),
    }
}

/// Stable across runs and Rust versions (unlike `DefaultHasher`), so a client computes the same id as the server.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

fn arg<T: DeserializeOwned>(args: &Value, name: &str) -> Result<T, AppError> {
    serde_json::from_value(args.get(name).cloned().unwrap_or(Value::Null))
        .map_err(|e| AppError::new("bad_args", format!("{name}: {e}")))
}

fn ok<T: serde::Serialize>(r: Result<T, AppError>) -> Result<Value, AppError> {
    r.and_then(|v| serde_json::to_value(v).map_err(|e| AppError::new("internal", e.to_string())))
}

/// The commands an agent may call, by their tauri-specta names and argument names (see `app/src/lib/bindings.ts`).
/// Window commands (`open_dashboard`) are left out on purpose.
pub async fn dispatch(app: AppHandle, command: &str, args: &Value) -> Result<Value, AppError> {
    let a = app.clone();
    match command {
        "ping" => Ok(instance_info()),
        "get_settings" => ok(commands::get_settings(a).await),
        "set_settings" => ok(commands::set_settings(a, arg(args, "settings")?).await),
        "get_capabilities" => ok(commands::get_capabilities(a).await),
        "engine_info" => ok(commands::engine_info(a).await),
        "get_paths" => ok(commands::get_paths(a).await),
        "reset_all" => ok(commands::reset_all(a, arg(args, "confirm")?).await),
        "dictation_start" => ok(commands::dictation_start(a).await),
        "dictation_stop" => ok(commands::dictation_stop(a).await),
        "dictation_cancel" => ok(commands::dictation_cancel(a).await),
        "pill_state" => ok(commands::pill_state(a).await),
        "paste_last" => ok(commands::paste_last(a).await),
        "mic_test" => ok(commands::mic_test(a, arg(args, "on")?).await),
        "list_devices" => ok(commands::list_devices().await),
        "list_models" => ok(commands::list_models(a).await),
        "download_model" => ok(commands::download_model(a, arg(args, "id")?).await),
        "cancel_download" => ok(commands::cancel_download(a, arg(args, "id")?).await),
        "delete_model" => ok(commands::delete_model(a, arg(args, "id")?).await),
        "select_model" => ok(commands::select_model(a, arg(args, "id")?).await),
        "import_model_file" => ok(commands::import_model_file(a, arg(args, "path")?).await),
        "history_list" => ok(commands::history_list(a, arg(args, "query")?).await),
        "history_edit" => ok(commands::history_edit(a, arg(args, "id")?, arg(args, "fin")?).await),
        "history_delete" => ok(commands::history_delete(a, arg(args, "id")?).await),
        "history_set_saved" => ok(commands::history_set_saved(a, arg(args, "id")?, arg(args, "saved")?).await),
        "history_audio" => ok(commands::history_audio(a, arg(args, "id")?).await),
        "history_retranscribe" => ok(commands::history_retranscribe(a, arg(args, "id")?, arg(args, "model")?).await),
        "fix_last_apply" => ok(commands::fix_last_apply(a, arg(args, "id")?, arg(args, "fin")?).await),
        "stats" => ok(commands::stats(a).await),
        "learning_metrics" => ok(commands::learning_metrics(a).await),
        "dictionary_list" => ok(commands::dictionary_list(a).await),
        "dictionary_upsert" => ok(commands::dictionary_upsert(a, arg(args, "entry")?).await),
        "dictionary_set_status" => ok(commands::dictionary_set_status(a, arg(args, "id")?, arg(args, "status")?).await),
        "dictionary_delete" => ok(commands::dictionary_delete(a, arg(args, "id")?).await),
        "suggestions_list" => ok(commands::suggestions_list(a).await),
        "suggestion_answer" => ok(commands::suggestion_answer(a, arg(args, "id")?, arg(args, "yes")?).await),
        "provider_upsert" => ok(commands::provider_upsert(a, arg(args, "provider")?, arg(args, "api_key")?).await),
        "providers_list" => ok(commands::providers_list(a).await),
        "meeting_sources" => ok(commands::meeting_sources().await),
        "meeting_start" => ok(commands::meeting_start(a, arg(args, "mic")?, arg(args, "loopback")?).await),
        "meeting_pause" => ok(commands::meeting_pause(a).await),
        "meeting_resume" => ok(commands::meeting_resume(a).await),
        "meeting_stop" => ok(commands::meeting_stop(a).await),
        "recordings_list" => ok(commands::recordings_list(a).await),
        "recording_get" => ok(commands::recording_get(a, arg(args, "id")?).await),
        "recording_update" => {
            ok(commands::recording_update(a, arg(args, "id")?, arg(args, "title")?, arg(args, "notes")?).await)
        }
        "recording_delete" => ok(commands::recording_delete(a, arg(args, "id")?).await),
        "recording_transcribe" => ok(commands::recording_transcribe(a, arg(args, "id")?, arg(args, "model")?).await),
        "recording_cancel_job" => ok(commands::recording_cancel_job(a, arg(args, "id")?).await),
        "recording_export" => ok(commands::recording_export(a, arg(args, "id")?, arg(args, "format")?).await),
        "recording_import" => ok(commands::recording_import(a, arg(args, "path")?).await),
        "hotkey" => ok(keys::inject(
            &app,
            arg(args, "action")?,
            arg(args, "down")?,
            arg::<Option<bool>>(args, "heard")?.unwrap_or(true),
            arg(args, "audio")?,
        )),
        "desktop" => {
            let change = serde_json::from_value(args.clone()).map_err(|e| AppError::new("bad_args", e.to_string()))?;
            desktop::change(&app, change)
        }
        "deafen" => {
            faults::deafen(arg(args, "decodes")?);
            Ok(Value::Null)
        }
        "fake_mic" => {
            let delay_ms = arg::<Option<u64>>(args, "delay_ms")?.unwrap_or(0);
            let told = arg::<Option<bool>>(args, "told")?.unwrap_or(true);
            ok(mic::plug(&crate::core::get(&app), arg(args, "path")?, delay_ms, told))
        }
        "mic_state" => {
            let mics = &crate::core::get(&app).mics;
            Ok(json!({ "open": mics.is_open(), "proofs": mics.proofs() }))
        }
        "stt_worker_pids" => {
            let core = crate::core::get(&app);
            Ok(json!({ "dictation": core.stt.worker_pid().await, "meetings": core.meet_stt.worker_pid().await }))
        }
        "quit" => ok(commands::quit(a).await),
        other => Err(AppError::new("unknown_command", other.to_string())),
    }
}

/// Runs `command` and returns the reply body `{"ok": ..}` or `{"err": ..}`.
pub async fn reply(app: AppHandle, command: &str, args: &str) -> Value {
    let result = match serde_json::from_str::<Value>(if args.trim().is_empty() { "{}" } else { args }) {
        Ok(v) => dispatch(app, command, &v).await,
        Err(e) => Err(AppError::new("bad_args", e.to_string())),
    };
    match result {
        Ok(v) => json!({ "ok": v }),
        Err(e) => json!({ "err": e }),
    }
}

/// The legacy path (a second instance forwarded over single-instance): run, then write the reply to `out`.
pub fn call(app: &AppHandle, command: String, args: String, out: Option<PathBuf>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let body = reply(app, &command, &args).await;
        match out {
            Some(out) => {
                if let Err(e) = write_atomic(&out, &body.to_string()) {
                    log::error!("e2e: writing {}: {e}", out.display());
                }
            }
            None => log::info!("e2e call {command}: replied"),
        }
    });
}

pub fn write_atomic(path: &Path, body: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, body)?;
    std::fs::rename(tmp, path)
}

pub fn instance_info() -> Value {
    let data = crate::core::data_dir();
    let dir = E2eDir::of(&data);
    json!({
        "pid": std::process::id(),
        "version": env!("CARGO_PKG_VERSION"),
        "headless": crate::core::headless(),
        "data_dir": data,
        "dbus_id": dbus_id(std::env::var_os("VOICEFLOW_DATA_DIR").filter(|v| !v.is_empty()).map(PathBuf::from).as_deref()),
        "socket": dir.socket(),
        "events": dir.events(),
        "sink": dir.sink(),
        "gdk_backend": std::env::var("GDK_BACKEND").unwrap_or_default(),
        "wayland_display": std::env::var("WAYLAND_DISPLAY").unwrap_or_default(),
        "display": std::env::var("DISPLAY").unwrap_or_default(),
        "t_ms": crate::core::since_start_ms() as u64,
    })
}

/// Creates `e2e/` and starts the events log. Called from setup before the core starts, so no event is missed.
pub fn start_events(app: &AppHandle) {
    let dir = E2eDir::current();
    if let Err(e) = std::fs::create_dir_all(&dir.0) {
        log::error!("e2e: creating {}: {e}", dir.0.display());
        return;
    }
    events::start(app, &dir.events());
}

/// Starts the control socket and writes `instance.json`. Called from setup once the core is managed.
pub fn start_control(app: &AppHandle) {
    let dir = E2eDir::current();
    control::serve(app, &dir.socket());
    if let Err(e) = write_atomic(&dir.instance(), &instance_info().to_string()) {
        log::error!("e2e: writing instance.json: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dbus_id_is_keyed_by_the_data_dir() {
        assert_eq!(dbus_id(None), "io.github.infiniv.VoiceFlow");
        let a = dbus_id(Some(Path::new("/tmp/vf-a")));
        let b = dbus_id(Some(Path::new("/tmp/vf-b")));
        assert_ne!(a, b);
        assert_eq!(a, dbus_id(Some(Path::new("/tmp/vf-a"))), "stable for the client and the server");
        // A D-Bus name element may not start with a digit and only holds [A-Za-z0-9_].
        let last = a.rsplit('.').next().unwrap();
        assert!(last.starts_with("e2e_") && last.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'), "{a}");
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn layout_is_under_the_data_dir() {
        let d = E2eDir::of(Path::new("/tmp/x"));
        assert_eq!(d.socket(), Path::new("/tmp/x/e2e/control.sock"));
        assert_eq!(d.events(), Path::new("/tmp/x/e2e/events.jsonl"));
        assert_eq!(d.sink(), Path::new("/tmp/x/e2e/delivered.txt"));
    }
}
