//! The control socket `$VOICEFLOW_DATA_DIR/e2e/control.sock`: one JSON line in (`{"argv": [...]}`, the CLI argv
//! minus the executable), one JSON line out (`{"ok": ..}` or `{"err": ..}`). A client needs no display, no D-Bus and
//! no Tauri, so `voiceflow e2e call` and `voiceflow ptt` reach exactly the instance that owns the data dir.
#![allow(clippy::print_stdout, clippy::print_stderr, reason = "the e2e CLI client answers on stdout/stderr")]

use serde_json::{Value, json};
use std::path::Path;
use tauri::AppHandle;

/// How long a client waits for a reply (`select_model` loads a model before it answers).
#[cfg(unix)]
const REPLY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

/// Runs one forwarded argv in the instance and returns the reply.
#[cfg_attr(not(unix), allow(dead_code, reason = "only the socket calls it"))]
fn handle(app: &AppHandle, argv: &[String]) -> Value {
    use crate::cli::Cli;
    match crate::cli::parse(argv) {
        // `--out` is relative to the client's cwd, so the client writes it.
        Ok(Cli::E2eCall { command, args, .. }) => {
            tauri::async_runtime::block_on(super::reply(app.clone(), &command, &args))
        }
        Ok(cli @ Cli::Ptt { .. }) => {
            crate::handle_cli(app, cli);
            json!({ "ok": null })
        }
        Ok(other) => {
            json!({ "err": { "code": "unsupported", "message": format!("not a control command: {other:?}") } })
        }
        Err(e) => json!({ "err": { "code": "bad_args", "message": e } }),
    }
}

#[cfg(unix)]
pub fn serve(app: &AppHandle, path: &Path) {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;
    // Single-instance (keyed by the data dir) already refused a second owner, so a socket file here is stale.
    let _ = std::fs::remove_file(path);
    let listener = match UnixListener::bind(path) {
        Ok(l) => l,
        Err(e) => {
            log::error!("e2e: control socket {}: {e}", path.display());
            return;
        }
    };
    log::info!("e2e control socket {}", path.display());
    let app = app.clone();
    std::thread::Builder::new()
        .name("vf-e2e-control".into())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let app = app.clone();
                std::thread::spawn(move || {
                    let mut line = String::new();
                    if BufReader::new(&stream).read_line(&mut line).is_err() {
                        return;
                    }
                    let body = match serde_json::from_str::<Value>(&line) {
                        Ok(v) => match serde_json::from_value::<Vec<String>>(v["argv"].clone()) {
                            Ok(argv) => handle(&app, &argv),
                            Err(e) => json!({ "err": { "code": "bad_request", "message": e.to_string() } }),
                        },
                        Err(e) => json!({ "err": { "code": "bad_request", "message": e.to_string() } }),
                    };
                    let _ = (&stream).write_all(format!("{body}\n").as_bytes());
                });
            }
        })
        .map(|_| ())
        .unwrap_or_else(|e| log::error!("e2e: control thread: {e}"));
}

#[cfg(not(unix))]
pub fn serve(_app: &AppHandle, _path: &Path) {
    log::warn!("e2e: no control socket on this platform; use the single-instance forward");
}

/// Client side: sends `argv` to the instance owning `path` and returns its reply line. `Ok(None)` when no socket
/// exists (the caller falls back to the single-instance forward).
#[cfg(unix)]
pub fn send(path: &Path, argv: &[String]) -> Result<Option<Value>, String> {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    if !path.exists() {
        return Ok(None);
    }
    let mut stream = UnixStream::connect(path)
        .map_err(|e| format!("no instance answers on {} ({e}); is it running?", path.display()))?;
    stream.set_read_timeout(Some(REPLY_TIMEOUT)).ok();
    stream.write_all(format!("{}\n", json!({ "argv": argv })).as_bytes()).map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line).map_err(|e| format!("reading the reply: {e}"))?;
    serde_json::from_str(&line).map(Some).map_err(|e| format!("bad reply {line:?}: {e}"))
}

#[cfg(not(unix))]
pub fn send(_path: &Path, _argv: &[String]) -> Result<Option<Value>, String> {
    Ok(None)
}

/// `main`'s side of `ptt` and `e2e call` in e2e builds. Returns the exit code when the control socket handled it,
/// `None` to fall back to the single-instance forward.
pub fn forward(cli: &crate::cli::Cli, argv: &[String]) -> Option<i32> {
    use crate::cli::Cli;
    let argv: Vec<String> = match cli {
        // The instance runs elsewhere: make the audio path absolute before sending it.
        Cli::Ptt { audio_file: Some(f), .. } => argv
            .iter()
            .map(|a| {
                if Path::new(a) == f {
                    std::path::absolute(f).unwrap_or(f.clone()).display().to_string()
                } else {
                    a.clone()
                }
            })
            .collect(),
        Cli::Ptt { .. } | Cli::E2eCall { .. } => argv.to_vec(),
        _ => return None,
    };
    match send(&super::E2eDir::current().socket(), &argv) {
        Ok(None) => None,
        Ok(Some(reply)) => {
            if let Cli::E2eCall { out, .. } = cli {
                println!("{reply}");
                if let Some(out) = out
                    && let Err(e) = super::write_atomic(out, &reply.to_string())
                {
                    eprintln!("voiceflow: writing {}: {e}", out.display());
                }
            }
            Some(if reply.get("ok").is_some() { 0 } else { 1 })
        }
        Err(e) => {
            eprintln!("voiceflow: {e}");
            Some(3)
        }
    }
}
