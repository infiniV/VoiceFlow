//! `e2e` feature only: runs a command's handler from `voiceflow e2e call` and writes the JSON result to a file.

use crate::commands::{self, AppError};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::path::Path;
use tauri::AppHandle;

fn arg<T: DeserializeOwned>(args: &Value, name: &str) -> Result<T, AppError> {
    serde_json::from_value(args.get(name).cloned().unwrap_or(Value::Null))
        .map_err(|e| AppError::new("bad_args", format!("{name}: {e}")))
}

fn ok<T: serde::Serialize>(r: Result<T, AppError>) -> Result<Value, AppError> {
    r.and_then(|v| serde_json::to_value(v).map_err(|e| AppError::new("internal", e.to_string())))
}

async fn dispatch(app: AppHandle, command: &str, args: &Value) -> Result<Value, AppError> {
    let a = app.clone();
    match command {
        "get_settings" => ok(commands::get_settings(a).await),
        "set_settings" => ok(commands::set_settings(a, arg(args, "settings")?).await),
        "get_capabilities" => ok(commands::get_capabilities(a).await),
        "get_paths" => ok(commands::get_paths(a).await),
        "dictation_start" => ok(commands::dictation_start(a).await),
        "dictation_stop" => ok(commands::dictation_stop(a).await),
        "list_devices" => ok(commands::list_devices().await),
        "list_models" => ok(commands::list_models(a).await),
        "select_model" => ok(commands::select_model(a, arg(args, "id")?).await),
        "history_list" => ok(commands::history_list(a, arg(args, "query")?).await),
        "history_edit" => ok(commands::history_edit(a, arg(args, "id")?, arg(args, "fin")?).await),
        "stats" => ok(commands::stats(a).await),
        "learning_metrics" => ok(commands::learning_metrics(a).await),
        "dictionary_list" => ok(commands::dictionary_list(a).await),
        "providers_list" => ok(commands::providers_list(a).await),
        "meeting_sources" => ok(commands::meeting_sources().await),
        "meeting_start" => ok(commands::meeting_start(a, arg(args, "mic")?, arg(args, "loopback")?).await),
        "meeting_stop" => ok(commands::meeting_stop(a).await),
        "recordings_list" => ok(commands::recordings_list(a).await),
        "recording_get" => ok(commands::recording_get(a, arg(args, "id")?).await),
        "recording_transcribe" => ok(commands::recording_transcribe(a, arg(args, "id")?, arg(args, "model")?).await),
        "stt_worker_pids" => {
            let core = crate::core::get(&app);
            Ok(json!({ "dictation": core.stt.worker_pid().await, "meetings": core.meet_stt.worker_pid().await }))
        }
        other => Err(AppError::new("unknown_command", other.to_string())),
    }
}

pub fn call(app: &AppHandle, command: String, args: String, out: std::path::PathBuf) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = match serde_json::from_str::<Value>(if args.trim().is_empty() { "{}" } else { &args }) {
            Ok(v) => dispatch(app, &command, &v).await,
            Err(e) => Err(AppError::new("bad_args", e.to_string())),
        };
        let body = match result {
            Ok(v) => json!({ "ok": v }),
            Err(e) => json!({ "err": e }),
        };
        if let Err(e) = write_atomic(&out, &body.to_string()) {
            log::error!("e2e: writing {}: {e}", out.display());
        }
    });
}

fn write_atomic(path: &Path, body: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, body)?;
    std::fs::rename(tmp, path)
}
