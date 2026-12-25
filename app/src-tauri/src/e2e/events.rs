//! `$VOICEFLOW_DATA_DIR/e2e/events.jsonl`: one line per emitted event, `{"seq", "t_ms", "event", "payload"}`, so an
//! agent waits on state (`voiceflow e2e wait`) instead of sleeping. `LevelEvent` (30 Hz meter) is left out.
//! Test-mode markers ([`note`]): `AudioFileEnd {path, kind}` when a `--audio-file` or `file:` source has played its
//! last sample.
#![allow(clippy::print_stdout, clippy::print_stderr, reason = "the e2e CLI client answers on stdout/stderr")]

use crate::events::*;
use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Listener};
use tauri_specta::Event;

struct Log {
    file: std::fs::File,
    seq: u64,
}

static LOG: std::sync::OnceLock<Arc<Mutex<Log>>> = std::sync::OnceLock::new();

fn append(log: &Mutex<Log>, event: &str, payload: Value) {
    let mut l = log.lock().unwrap_or_else(|p| p.into_inner());
    l.seq += 1;
    let text = line(l.seq, event, payload);
    let _ = writeln!(l.file, "{text}");
}

/// A test-mode marker that is not an app event (e.g. `AudioFileEnd`), in the same log and sequence.
pub fn note(event: &str, payload: Value) {
    if let Some(log) = LOG.get() {
        append(log, event, payload);
    }
}

fn line(seq: u64, event: &str, payload: Value) -> String {
    json!({ "seq": seq, "t_ms": crate::core::since_start_ms() as u64, "event": event, "payload": payload }).to_string()
}

/// Listens on the raw event (no typed round trip, which panics on a payload it cannot read back, e.g. a NaN level).
fn record<E: Event>(app: &AppHandle, log: &Arc<Mutex<Log>>, name: &'static str) {
    let log = log.clone();
    // The app mounts its events without a plugin prefix, so the wire name is `E::NAME`.
    app.listen_any(E::NAME, move |e| {
        append(&log, name, serde_json::from_str(e.payload()).unwrap_or(Value::Null));
    });
}

pub fn start(app: &AppHandle, path: &Path) {
    let file = match std::fs::OpenOptions::new().create(true).append(true).open(path) {
        Ok(f) => f,
        Err(e) => {
            log::error!("e2e: events log {}: {e}", path.display());
            return;
        }
    };
    let log = LOG.get_or_init(|| Arc::new(Mutex::new(Log { file, seq: 0 }))).clone();
    record::<PhaseEvent>(app, &log, "PhaseEvent");
    record::<PillEvent>(app, &log, "PillEvent");
    record::<PartialEvent>(app, &log, "PartialEvent");
    record::<DeliveredEvent>(app, &log, "DeliveredEvent");
    record::<TakeEvent>(app, &log, "TakeEvent");
    record::<UpdateEvent>(app, &log, "UpdateEvent");
    record::<ModelEvent>(app, &log, "ModelEvent");
    record::<MeetingEvent>(app, &log, "MeetingEvent");
    record::<JobEvent>(app, &log, "JobEvent");
    record::<CapabilitiesEvent>(app, &log, "CapabilitiesEvent");
    record::<LearnedEvent>(app, &log, "LearnedEvent");
    log::info!("e2e events log {}", path.display());
}

/// True when the JSON line names `event` and contains every needle.
pub fn matches(line: &str, event: &str, contains: &[String]) -> bool {
    let named = serde_json::from_str::<Value>(line).ok().is_some_and(|v| v["event"] == event);
    named && contains.iter().all(|c| line.contains(c.as_str()))
}

/// The first line after line number `since` (1-based count of lines to skip) that matches, polling until `timeout`.
pub fn wait(path: &Path, event: &str, contains: &[String], since: usize, timeout: Duration) -> Option<String> {
    let start = Instant::now();
    loop {
        if let Ok(text) = std::fs::read_to_string(path) {
            // Only complete lines: a writer may be mid-line.
            let complete = text.rfind('\n').map_or("", |i| &text[..i]);
            if let Some(l) = complete.lines().skip(since).find(|l| matches(l, event, contains)) {
                return Some(l.to_string());
            }
        }
        if start.elapsed() >= timeout {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// `voiceflow e2e wait`: prints the matching line and returns 0, or 1 on timeout.
pub fn wait_cli(event: &str, contains: &[String], since: usize, timeout_s: u64) -> i32 {
    let path = super::E2eDir::current().events();
    match wait(&path, event, contains, since, Duration::from_secs(timeout_s)) {
        Some(l) => {
            println!("{l}");
            0
        }
        None => {
            eprintln!(
                "voiceflow: no {event} containing {contains:?} after line {since} of {} within {timeout_s} s",
                path.display()
            );
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_needs_the_event_name_and_every_needle() {
        let l = line(3, "JobEvent", json!({"id": 1, "kind": "Transcribe", "state": "Done"}));
        assert!(matches(&l, "JobEvent", &[]));
        assert!(matches(&l, "JobEvent", &["Done".into(), "Transcribe".into()]));
        assert!(!matches(&l, "JobEvent", &["Failed".into()]));
        assert!(!matches(&l, "PhaseEvent", &[]));
        assert!(!matches("not json", "JobEvent", &[]));
    }

    #[test]
    fn wait_skips_old_lines_and_partial_lines() {
        let dir = std::env::temp_dir().join(format!("vf-e2e-wait-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("events.jsonl");
        let old = line(1, "PhaseEvent", json!("Idle"));
        let new = line(2, "PhaseEvent", json!("Idle"));
        std::fs::write(&path, format!("{old}\n{new}\n{}", &new[..10])).unwrap();
        let ms = Duration::from_millis(100);
        assert_eq!(wait(&path, "PhaseEvent", &[], 0, ms), Some(old));
        assert_eq!(wait(&path, "PhaseEvent", &[], 1, ms), Some(new));
        assert_eq!(wait(&path, "PhaseEvent", &[], 2, ms), None, "the partial third line is not read");
        assert_eq!(wait(&dir.join("missing"), "PhaseEvent", &[], 0, ms), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
