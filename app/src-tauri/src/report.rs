//! The problem report: one text the user reads whole and saves where they like. VoiceFlow sends it nowhere.
//!
//! It is put together from [`Facts`], which has a field for each thing that may be in it and none for anything else. No
//! text, app, window, word or name of a dictation has a way in.

use crate::commands::AppError;
use crate::core::Core;
use crate::crash::Crash;
use crate::{crash, logs};
use std::fmt::Write;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use vf_core::{
    CUSTOM_MODEL_PREFIX, Capabilities, CheckRow, Compositor, Delivery, DictationRecord, HistoryQuery, Outcome, Profile,
    Session,
};

const TAKES: u32 = 20;

struct Facts {
    version: &'static str,
    channel: &'static str,
    install: &'static str,
    os: String,
    desktop: String,
    checks: Vec<Check>,
    /// Which list of releases this copy follows and when it last looked. Not when its turn comes.
    updates: String,
    /// The chosen speech model.
    model: String,
    /// What it runs on, with the name of the graphics card if that is it. `None` while no model is loaded.
    backend: Option<String>,
    takes: Vec<Take>,
    crash: Option<Crash>,
    log: Vec<String>,
    speech_log: Vec<String>,
}

struct Check {
    what: String,
    state: String,
    method: String,
    why: String,
}

/// How long the parts of one dictation took.
struct Take {
    ended: &'static str,
    delivery: String,
    model: String,
    audio_ms: u64,
    stt_ms: u64,
    tail_ms: u64,
    rules_ms: u64,
    llm_ms: Option<u64>,
    paste_ms: u64,
}

/// An imported model is called what the user called its file.
fn model(id: &str) -> String {
    if id.starts_with(CUSTOM_MODEL_PREFIX) { "a model file of your own".into() } else { id.into() }
}

impl Take {
    fn of(d: &DictationRecord) -> Take {
        let ended = match &d.outcome {
            None => "running",
            Some(Outcome::Delivered) => "delivered",
            Some(Outcome::Kept { .. }) => "kept in history",
            Some(Outcome::Empty { .. }) => "no words",
            Some(Outcome::Failed { .. }) => "failed",
            Some(Outcome::Cancelled) => "cancelled",
            Some(Outcome::TooShort) => "too short",
        };
        let delivery = match (&d.outcome, &d.delivery) {
            (Some(Outcome::Delivered), Delivery::Pasted { method }) => format!("pasted by {method:?}"),
            (Some(Outcome::Delivered), Delivery::Sent { method }) => format!("sent by {method:?}"),
            (Some(Outcome::Delivered), Delivery::Copied { .. }) => "copied".into(),
            (Some(Outcome::Delivered), Delivery::NotPasted { .. }) => "not pasted".into(),
            _ => "nothing pasted".into(),
        };
        Take {
            ended,
            delivery,
            model: model(&d.stt_model.0),
            audio_ms: d.audio_ms,
            stt_ms: d.t_stt_ms,
            tail_ms: d.t_tail_ms,
            rules_ms: d.t_rules_ms,
            llm_ms: d.t_llm_ms,
            paste_ms: d.t_paste_ms,
        }
    }
}

impl Check {
    fn of(r: &CheckRow) -> Check {
        Check {
            what: r.capability.clone(),
            state: format!("{:?}", r.state),
            method: r.method.clone().unwrap_or_else(|| "none".into()),
            // Our own sentences. One may end in what the desktop answered. The fix is left out: it has paths in it.
            why: logs::scrub(&r.why),
        }
    }
}

fn install(flatpak: bool) -> &'static str {
    let exe = std::env::current_exe().unwrap_or_default();
    let built_here = exe.components().any(|c| c.as_os_str() == "target");
    match std::env::consts::OS {
        _ if flatpak => "Flatpak",
        _ if built_here => "built from source",
        "linux" if std::env::var_os("APPIMAGE").is_some() => "AppImage",
        "linux" if exe.starts_with("/usr") => "Linux package",
        "macos" => "Mac app",
        "windows" => "Windows installer",
        _ => "another way",
    }
}

fn os() -> String {
    let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = release.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).map(|n| n.trim_matches('"').to_string());
    format!("{}, {}", name.unwrap_or_else(|| std::env::consts::OS.into()), std::env::consts::ARCH)
}

fn desktop(caps: &Capabilities) -> String {
    match &caps.session {
        Session::Wayland { compositor: Compositor::Other(name) } => format!("{name} on Wayland"),
        Session::Wayland { compositor } => format!("{compositor:?} on Wayland"),
        Session::X11 { wm } => format!("{} on X11", wm.as_deref().unwrap_or("unknown")),
        other => format!("{other:?}"),
    }
}

fn facts(core: &Core) -> Facts {
    let logs = &core.paths.logs;
    let newest = HistoryQuery { search: None, offset: 0, limit: TAKES };
    let (log, speech_log) = logs::recent(logs);
    let kind = Profile::current().kind;
    Facts {
        version: env!("CARGO_PKG_VERSION"),
        channel: match kind {
            vf_core::ProfileKind::Release => "release",
            vf_core::ProfileKind::Dev => "development",
            vf_core::ProfileKind::Test => "test",
        },
        install: install(core.caps.flatpak),
        os: os(),
        desktop: desktop(&core.caps),
        updates: crate::updates::for_the_report(core),
        checks: core.report().rows.iter().map(Check::of).collect(),
        model: model(&core.settings().stt.model.0),
        backend: core.stt.info().map(|i| i.backend),
        takes: core.store.list_dictations(&newest).map(|p| p.items.iter().map(Take::of).collect()).unwrap_or_default(),
        crash: crash::last(logs),
        log,
        speech_log,
    }
}

fn render(f: &Facts) -> String {
    let mut s = String::new();
    let mut line = |l: std::fmt::Arguments<'_>| {
        // Writing to a string can't fail.
        let _ = writeln!(s, "{l}");
    };
    line(format_args!("VoiceFlow problem report"));
    line(format_args!("Nothing you said is in it. VoiceFlow has not sent it to anyone."));
    line(format_args!(""));
    line(format_args!("Version: {} ({}, {})", f.version, f.channel, f.install));
    line(format_args!("System: {}", f.os));
    line(format_args!("Desktop: {}", f.desktop));
    line(format_args!("Updates: {}", f.updates));
    line(format_args!("Speech model: {}", f.model));
    line(format_args!("It runs on: {}", f.backend.as_deref().unwrap_or("nothing now, no model is loaded")));

    line(format_args!("\nSystem check"));
    for c in &f.checks {
        line(format_args!("  {}: {}, {}. {}", c.what, c.state, c.method, c.why));
    }

    line(format_args!("\nLast crash"));
    match &f.crash {
        Some(c) => {
            line(format_args!("  {} in {}, version {}", c.at, c.part, c.version));
            line(format_args!("  {}: {}", c.place, c.what));
        }
        None => line(format_args!("  none")),
    }

    line(format_args!("\nThe last {} dictations, newest first (times in ms)", f.takes.len()));
    for t in &f.takes {
        let llm = t.llm_ms.map_or("no".into(), |ms| ms.to_string());
        line(format_args!(
            "  audio {}, speech {}, wait {}, rules {}, rewrite {llm}, paste {}: {}, {}, {}",
            t.audio_ms, t.stt_ms, t.tail_ms, t.rules_ms, t.paste_ms, t.ended, t.delivery, t.model
        ));
    }

    for (name, log) in [("Log", &f.log), ("Log of the speech worker", &f.speech_log)] {
        line(format_args!("\n{name}, the last {} lines", log.len()));
        for l in log {
            line(format_args!("  {l}"));
        }
    }
    s
}

/// What the user was shown last. Exactly this is saved.
static SHOWN: Mutex<Option<String>> = Mutex::new(None);

fn shown() -> std::sync::MutexGuard<'static, Option<String>> {
    SHOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn text(core: &Core) -> String {
    let text = render(&facts(core));
    *shown() = Some(text.clone());
    text
}

pub fn save(to: &Path) -> Result<(), AppError> {
    let text = shown().clone().ok_or_else(|| AppError::new("not_shown", "Open the report before you save it"))?;
    std::fs::write(to, text).map_err(|e| AppError::new("not_saved", format!("VoiceFlow couldn't write there: {e}")))
}

pub fn forget() {
    *shown() = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use vf_core::{AppId, CheckState, Fix, Kept, ModelId, PasteChord, SentTo};

    const MARK: &str = "orrery";

    /// A dictation with the mark in every field that can hold words.
    fn marked(outcome: Outcome, delivery: Delivery) -> DictationRecord {
        let m = || MARK.to_string();
        DictationRecord {
            id: None,
            created_at: "2026-12-24T12:00:00Z".into(),
            app: Some(AppId(m())),
            raw: m(),
            after_rules: m(),
            after_llm: Some(m()),
            pasted: m(),
            fin: Some(m()),
            edit_rate: None,
            audio_ms: 3210,
            stt_model: ModelId(format!("{CUSTOM_MODEL_PREFIX}{MARK}")),
            llm_model: Some(m()),
            t_stt_ms: 240,
            t_tail_ms: 90,
            t_rules_ms: 1,
            t_llm_ms: Some(300),
            t_paste_ms: 20,
            delivery,
            saved: false,
            outcome: Some(outcome),
            ended_at: None,
            has_audio: true,
            pauses: vec![],
            sent_to: SentTo::Service(m()),
        }
    }

    #[test]
    fn a_report_has_the_facts_and_none_of_the_words() {
        let reason = || MARK.to_string();
        let takes = [
            marked(Outcome::Delivered, Delivery::Copied { reason: reason() }),
            marked(Outcome::Delivered, Delivery::NotPasted { reason: reason(), press: PasteChord::CtrlV, rest: false }),
            marked(Outcome::Failed { error: reason() }, Delivery::Copied { reason: reason() }),
            marked(Outcome::Kept { why: Kept::Quiet }, Delivery::Copied { reason: reason() }),
        ];
        let row = CheckRow {
            capability: "hotkey".into(),
            method: Some("Portal".into()),
            state: CheckState::Degraded,
            why: "Works, mostly.".into(),
            fix: Some(Fix::Command { label: reason(), cmd: reason(), needs_root: false }),
        };
        let f = Facts {
            version: "2.0.0",
            channel: "test",
            install: "AppImage",
            os: "Arch Linux, x86_64".into(),
            desktop: "Hyprland on Wayland".into(),
            updates: "stable, never looked".into(),
            checks: vec![Check::of(&row)],
            model: model(&format!("{CUSTOM_MODEL_PREFIX}{MARK}")),
            backend: Some("vulkan:RTX 3060".into()),
            takes: takes.iter().map(Take::of).collect(),
            crash: Some(Crash {
                at: "2026-12-24T11:00:00Z".into(),
                version: "2.0.0".into(),
                part: "the speech worker".into(),
                place: "crates/vf-stt/src/worker.rs:7".into(),
                what: "index out of bounds (the rest is left out)".into(),
            }),
            log: vec!["[INFO] phase Idle".into()],
            speech_log: vec![],
        };
        let text = render(&f);
        assert!(!text.contains(MARK), "{text}");
        for part in [
            "Version: 2.0.0 (test, AppImage)",
            "System: Arch Linux, x86_64",
            "Desktop: Hyprland on Wayland",
            "Updates: stable, never looked",
            "It runs on: vulkan:RTX 3060",
            "hotkey: Degraded, Portal. Works, mostly.",
            "The last 4 dictations",
            "audio 3210, speech 240, wait 90, rules 1, rewrite 300, paste 20: delivered, copied",
            "crates/vf-stt/src/worker.rs:7: index out of bounds",
            "[INFO] phase Idle",
        ] {
            assert!(text.contains(part), "{part} is missing in {text}");
        }
        assert!(!text.contains('\u{2014}'));
    }

    #[test]
    fn what_is_saved_is_what_was_shown() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("report.txt");
        forget();
        assert_eq!(save(&to).unwrap_err().code, "not_shown");
        *shown() = Some("seen".into());
        save(&to).unwrap();
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "seen");
        assert_eq!(save(&dir.path().join("no/such/folder.txt")).unwrap_err().code, "not_saved");
        forget();
    }
}
