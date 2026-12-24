//! What a panic leaves behind: which part of VoiceFlow it was, the place in the source, and the kind of mistake. A
//! panic's message can carry what the user said (`unwrap` on a text, a slice error prints the string), so only messages
//! that are written out in the source are kept, and the known openings of the others.
//!
//! The place is in every build, also one without symbols.

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use vf_core::Profile;

/// Written when it happens.
const NEW: &str = "crash.json";
/// The same, once the user was told.
const TOLD: &str = "crash-last.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Crash {
    pub at: String,
    pub version: String,
    pub part: String,
    pub place: String,
    pub what: String,
}

/// Did the last run crash? Stays true until this one ends, or everything is erased.
static BEFORE: AtomicBool = AtomicBool::new(false);

/// From here on a panic in this process is written down. Call it first thing, once per process.
pub fn watch(part: &'static str) {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let crash = Crash {
            at: crate::core::now_iso(),
            version: env!("CARGO_PKG_VERSION").into(),
            part: part.into(),
            place: info.location().map_or("unknown".into(), |l| format!("{}:{}", short(l.file()), l.line())),
            what: what(info.payload()),
        };
        // Not through `log`: the thread may have panicked while it held the logger.
        let _ = writeln!(std::io::stderr(), "{part} panicked at {}: {}", crash.place, crash.what);
        let folder = Profile::current().paths().logs;
        if let Ok(json) = serde_json::to_vec_pretty(&crash) {
            let _ = std::fs::write(folder.join(NEW), json);
        }
        // Someone at a terminal asked for all of it.
        if cfg!(debug_assertions) && std::env::var_os("RUST_BACKTRACE").is_some_and(|v| v != "0") {
            usual(info);
        }
    }));
}

/// For the speech worker, before anything else it does: its crashes and its log.
pub fn watch_worker() {
    watch("the speech worker");
    crate::logs::speech();
}

/// Openings of messages that the standard library or `expect` continue with a value.
const OPENINGS: &[&str] = &[
    "called `Result::unwrap()` on an `Err` value",
    "called `Result::unwrap_err()` on an `Ok` value",
    "index out of bounds",
    "range start index",
    "range end index",
    "slice index starts at",
    "start byte index",
    "end byte index",
    "byte index",
    "begin <= end",
    "assertion `left == right` failed",
    "assertion `left != right` failed",
    "assertion failed",
    "internal error: entered unreachable code",
    "not implemented",
    "failed to spawn thread",
    "copy_from_slice",
    "source slice length",
    "mid > len",
];

fn what(payload: &(dyn std::any::Any + Send)) -> String {
    // A message without values is a part of the program.
    if let Some(fixed) = payload.downcast_ref::<&'static str>() {
        return crate::logs::scrub(fixed);
    }
    let Some(text) = payload.downcast_ref::<String>() else { return "no message".into() };
    match OPENINGS.iter().find(|o| text.starts_with(**o)) {
        Some(opening) => format!("{opening} (the rest is left out)"),
        None => format!("a message of {} characters, left out because it may quote someone", text.chars().count()),
    }
}

/// A source file without the folders of the computer it was built on.
fn short(file: &str) -> String {
    let file = file.replace('\\', "/");
    if let Some((_, rest)) = file.split_once("/registry/src/") {
        return rest.split_once('/').map_or(rest, |(_, f)| f).to_string();
    }
    for ours in ["app/src-tauri/", "crates/", "library/"] {
        if let Some(at) = file.find(ours).filter(|at| *at == 0 || file[..*at].ends_with('/')) {
            return file[at..].to_string();
        }
    }
    file.rsplit('/').next().unwrap_or_default().to_string()
}

fn read(file: PathBuf) -> Option<Crash> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

/// Looks once, at the start, whether the last run left something.
pub fn at_start(folder: &Path) {
    if std::fs::rename(folder.join(NEW), folder.join(TOLD)).is_ok() {
        BEFORE.store(true, Ordering::Relaxed);
        log::warn!("the last run crashed; the report has the place");
    }
}

pub fn before() -> bool {
    BEFORE.load(Ordering::Relaxed)
}

pub fn forget() {
    BEFORE.store(false, Ordering::Relaxed);
}

/// The newest crash that was written down.
pub fn last(folder: &Path) -> Option<Crash> {
    read(folder.join(NEW)).or_else(|| read(folder.join(TOLD)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::hint::black_box;

    const SAID: &str = "zebra crossing";

    fn payload(f: impl FnOnce() + std::panic::UnwindSafe) -> Box<dyn std::any::Any + Send> {
        std::panic::catch_unwind(f).unwrap_err()
    }

    #[test]
    fn what_was_said_is_in_no_message() {
        fn cut(s: &'static str, at: usize) -> impl FnOnce() + std::panic::UnwindSafe {
            move || {
                black_box(&s[..black_box(at)]);
            }
        }
        let failed = || black_box(Err::<(), _>(SAID.to_string()));
        let all = [
            payload(|| failed().unwrap()),
            payload(|| failed().expect("reading")),
            payload(|| panic!("could not paste {}", black_box(SAID))),
            payload(|| assert_eq!(black_box(SAID), "other")),
            payload(cut("zebra crossing \u{e9}", 16)),
            payload(cut(SAID, 99)),
            payload(|| std::panic::panic_any(SAID.to_string())),
            payload(|| std::panic::panic_any(7)),
        ]
        .map(|p| what(p.as_ref()));
        for w in &all {
            assert!(!w.contains("zebra") && !w.contains("crossing"), "{w}");
        }
        assert!(all[0].starts_with("called `Result::unwrap()` on an `Err` value"), "{all:?}");
        assert!(all[1].starts_with("a message of "), "{all:?}");
        assert!(all[3].starts_with("assertion `left == right` failed"), "{all:?}");
        assert_eq!(all[7], "no message");
        let fixed = payload(|| panic!("the queue is gone"));
        assert_eq!(what(fixed.as_ref()), "the queue is gone", "our own words stay");
    }

    #[test]
    fn a_place_has_no_folder_of_the_build_computer() {
        for (file, want) in [
            ("crates/vf-stt/src/worker.rs", "crates/vf-stt/src/worker.rs"),
            ("/home/mika/vf/app/src-tauri/src/core.rs", "app/src-tauri/src/core.rs"),
            (r"C:\Users\mika\vf\crates\vf-core\src\ids.rs", "crates/vf-core/src/ids.rs"),
            ("/home/mika/.cargo/registry/src/index.crates.io-1/tokio-1.55.0/src/lib.rs", "tokio-1.55.0/src/lib.rs"),
            ("/rustc/abc/library/core/src/str/mod.rs", "library/core/src/str/mod.rs"),
            ("/home/mika/elsewhere/build.rs", "build.rs"),
        ] {
            assert_eq!(short(file), want);
        }
    }

    /// Not a test by itself: the next one runs it in a program of its own, whose hook it may change.
    #[test]
    fn crash_when_the_environment_says_so() {
        if std::env::var_os("VF_TEST_CRASH").is_some() {
            watch("a test");
            black_box(Err::<(), _>(SAID.to_string())).unwrap();
        }
    }

    #[test]
    fn a_crash_is_written_down_told_once_and_kept_for_the_report() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("logs");
        std::fs::create_dir_all(&folder).unwrap();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "crash::tests::crash_when_the_environment_says_so", "--nocapture"])
            .env("VF_TEST_CRASH", "1")
            .env("VOICEFLOW_DATA_DIR", dir.path())
            .env_remove("RUST_BACKTRACE")
            .output()
            .unwrap();
        assert!(!out.status.success());
        let printed = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(printed.contains("a test panicked at app/src-tauri/src/crash.rs:"), "{printed}");
        let file = std::fs::read_to_string(folder.join(NEW)).unwrap();
        for text in [&printed, &file] {
            assert!(!text.contains(SAID), "{text}");
        }
        let crash = last(&folder).unwrap();
        assert_eq!((crash.part.as_str(), crash.version.as_str()), ("a test", env!("CARGO_PKG_VERSION")));
        assert!(!before());
        at_start(&folder);
        assert!(before());
        assert_eq!(last(&folder), Some(crash));
        forget();
        at_start(&folder);
        assert!(!before(), "once is enough");
    }
}
