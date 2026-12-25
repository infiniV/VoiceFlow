//! What is written to the log and how much of it is kept. The rule: numbers, states and our own names. Never what was
//! dictated, a dictionary word, a window title, a key, a file the user named, or a device (many carry their owner's
//! name). The home folder and the user's name are taken out of every line here, whoever wrote it.
//!
//! The app writes `voiceflow.log`, one megabyte and two older ones. The speech worker is another process and writes
//! `speech.log`, one megabyte and one older one. That is weeks of normal use, and it stays on this computer.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::{Mutex, OnceLock, PoisonError};
use vf_core::Profile;

const MAX_BYTES: u64 = 1_000_000;
const OLDER: usize = 2;
const APP: &str = "voiceflow";
const APP_FILE: &str = "voiceflow.log";
const SPEECH_FILE: &str = "speech.log";
const SPEECH_OLD: &str = "speech_old.log";

/// The crates of this repo. Others get no say below a warning: nobody here checked what they write.
const OURS: &[&str] = &[
    "vf_audio",
    "vf_context",
    "vf_core",
    "vf_input",
    "vf_llm",
    "vf_meetings",
    "vf_net",
    "vf_output",
    "vf_platform",
    "vf_store",
    "vf_stt",
    "vf_text",
    "vf_update",
];

struct Names {
    homes: Vec<String>,
    user: Option<String>,
}

impl Names {
    fn new(home: Option<&Path>, user: Option<String>) -> Names {
        let mut homes = Vec::new();
        for path in home.into_iter().flat_map(|h| [Some(h.to_path_buf()), h.canonicalize().ok()]).flatten() {
            let path = path.to_string_lossy().into_owned();
            // As `{:?}` writes a Windows path.
            homes.extend([path.replace('\\', "\\\\"), path]);
        }
        homes.retain(|h| h.len() > 1);
        homes.sort_by_key(|h| std::cmp::Reverse(h.len()));
        homes.dedup();
        let folder = home.and_then(|h| h.file_name()).map(|n| n.to_string_lossy().into_owned());
        Names { homes, user: user.or(folder).filter(|u| !u.is_empty()) }
    }

    fn scrub(&self, line: &str) -> String {
        let mut line = line.to_string();
        for home in &self.homes {
            line = line.replace(home, "~");
        }
        match &self.user {
            Some(user) => without_word(&line, user),
            None => line,
        }
    }
}

/// `line` with `<user>` for every `word` that is not part of a longer one.
fn without_word(line: &str, word: &str) -> String {
    let joins = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '-' || c == '_');
    let (mut out, mut from) = (String::with_capacity(line.len()), 0);
    for (at, _) in line.match_indices(word) {
        let end = at + word.len();
        if !joins(line[..at].chars().next_back()) && !joins(line[end..].chars().next()) {
            out.push_str(&line[from..at]);
            out.push_str("<user>");
            from = end;
        }
    }
    out.push_str(&line[from..]);
    out
}

/// `line` without the home folder and the name of the person signed in.
pub fn scrub(line: &str) -> String {
    static NAMES: OnceLock<Names> = OnceLock::new();
    let user = || ["USER", "USERNAME"].iter().find_map(|v| std::env::var(v).ok());
    NAMES.get_or_init(|| Names::new(dirs::home_dir().as_deref(), user())).scrub(line)
}

fn line(record_level: log::Level, target: &str, message: &std::fmt::Arguments<'_>) -> String {
    let now = time::OffsetDateTime::now_utc();
    let at = time::macros::format_description!("[[[year]-[month]-[day]][[[hour]:[minute]:[second]]");
    scrub(&format!("{}[{record_level}][{target}] {message}", now.format(&at).unwrap_or_default()))
}

/// The app's log: the terminal, and the file if it can be written.
pub fn plugin(folder: &Path) -> tauri::plugin::TauriPlugin<tauri::Wry> {
    use tauri_plugin_log::{Builder, RotationStrategy, Target, TargetKind};
    let mut targets = vec![Target::new(TargetKind::Stdout)];
    // The log plugin stops the whole app when it can't write its file.
    let writable = std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::OpenOptions::new().append(true).create(true).open(folder.join(APP_FILE)));
    if writable.is_ok() {
        targets.push(Target::new(TargetKind::Folder { path: folder.into(), file_name: Some(APP.into()) }));
    }
    let mut b = Builder::new()
        .format(|out, message, record| out.finish(format_args!("{}", line(record.level(), record.target(), message))))
        .max_file_size(MAX_BYTES.into())
        .rotation_strategy(RotationStrategy::KeepSome(OLDER))
        .targets(targets)
        .level(log::LevelFilter::Warn)
        .level_for(
            "voiceflow_lib",
            std::env::var("VOICEFLOW_LOG").ok().and_then(|v| v.parse().ok()).unwrap_or(log::LevelFilter::Info),
        );
    for ours in OURS {
        b = b.level_for(*ours, log::LevelFilter::Info);
    }
    b.build()
}

struct Speech(Mutex<std::fs::File>);

impl log::Log for Speech {
    fn enabled(&self, m: &log::Metadata<'_>) -> bool {
        let ours = OURS.iter().any(|o| m.target().split("::").next() == Some(o));
        m.level() <= if ours { log::Level::Info } else { log::Level::Warn }
    }

    fn log(&self, r: &log::Record<'_>) {
        if self.enabled(r.metadata()) {
            let line = line(r.level(), r.target(), r.args());
            let _ = writeln!(self.0.lock().unwrap_or_else(PoisonError::into_inner), "{line}");
        }
    }

    fn flush(&self) {}
}

/// The log of the speech worker, which has none otherwise. Its stdout is the app's protocol.
pub fn speech() {
    let folder = Profile::current().paths().logs;
    let file = folder.join(SPEECH_FILE);
    if file.metadata().is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::rename(&file, folder.join(SPEECH_OLD));
    }
    // No folder, no log: `voiceflow transcribe` makes none.
    let Ok(file) = std::fs::OpenOptions::new().append(true).create(true).open(file) else { return };
    static LOG: OnceLock<Speech> = OnceLock::new();
    if log::set_logger(LOG.get_or_init(|| Speech(Mutex::new(file)))).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
}

/// The last `lines` lines of a log, oldest first.
fn tail(file: &Path, lines: usize) -> Vec<String> {
    const LONGEST: u64 = 400;
    let read = || -> std::io::Result<Vec<u8>> {
        let mut f = std::fs::File::open(file)?;
        let from = f.metadata()?.len().saturating_sub(lines as u64 * LONGEST);
        f.seek(SeekFrom::Start(from))?;
        let mut bytes = Vec::new();
        f.read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    let bytes = read().unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].iter().map(|l| scrub(l)).collect()
}

/// The ends of both logs, for a report.
pub fn recent(folder: &Path) -> (Vec<String>, Vec<String>) {
    (tail(&folder.join(APP_FILE), 200), tail(&folder.join(SPEECH_FILE), 60))
}

/// Empties the log this process writes and deletes all else in the folder. Returns the links that led out of it.
pub fn clear(folder: &Path) -> std::io::Result<Vec<std::path::PathBuf>> {
    let (mut links, mut error) = (Vec::new(), None);
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let done = if name == APP_FILE && entry.file_type()?.is_file() {
            std::fs::OpenOptions::new().write(true).open(entry.path()).and_then(|f| f.set_len(0)).map(|()| Vec::new())
        } else {
            vf_core::clear_inside(folder, &name.to_string_lossy())
        };
        match done {
            Ok(l) => links.extend(l),
            Err(e) => error = error.or(Some(e)),
        }
    }
    error.map_or(Ok(links), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_line_says_where_the_user_lives_or_who_they_are() {
        let n = Names::new(Some(Path::new("/home/mika")), Some("mika".into()));
        for (line, want) in [
            ("creating /home/mika/.local/share/x: denied", "creating ~/.local/share/x: denied"),
            ("/run/media/mika/disk", "/run/media/<user>/disk"),
            ("mika", "<user>"),
            ("mika's keyboard, mikado, x-mika", "<user>'s keyboard, mikado, x-mika"),
            ("nothing to hide", "nothing to hide"),
        ] {
            assert_eq!(n.scrub(line), want);
        }
        let win = Names::new(Some(Path::new(r"C:\Users\Mika")), Some("Mika".into()));
        assert_eq!(win.scrub(r#"open "C:\\Users\\Mika\\a.wav" C:\Users\Mika\b"#), r#"open "~\\a.wav" ~\b"#);
        // A service account may live in `/`, which is no reason to take every slash out.
        assert_eq!(Names::new(Some(Path::new("/")), None).scrub("/tmp/a"), "/tmp/a");
    }

    #[test]
    fn a_line_has_its_time_level_and_target() {
        let l = line(log::Level::Info, "vf_stt", &format_args!("hello"));
        assert!(l.starts_with("[20") && l.ends_with("[INFO][vf_stt] hello"), "{l}");
        assert_eq!(l.matches('[').count(), 4, "{l}");
    }

    #[test]
    fn every_crate_of_this_repo_is_heard() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates");
        let mut names: Vec<String> = std::fs::read_dir(crates)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.join("Cargo.toml").is_file())
            .map(|p| p.file_name().unwrap().to_string_lossy().replace('-', "_"))
            // A tool for us, not a part of the app.
            .filter(|n| n != "vf_bench")
            .collect();
        names.sort();
        assert_eq!(names, OURS);
    }

    #[test]
    fn a_report_gets_the_end_and_a_reset_leaves_an_empty_log() {
        let dir = tempfile::tempdir().unwrap();
        let app: String = (0..5000).map(|i| format!("line {i}\n")).collect();
        for (name, body) in [(APP_FILE, app.as_str()), (SPEECH_FILE, "one\ntwo\n"), ("voiceflow_2026.log", "old")] {
            std::fs::write(dir.path().join(name), body).unwrap();
        }
        let (a, s) = recent(dir.path());
        assert_eq!((a.len(), a[0].as_str(), a[199].as_str()), (200, "line 4800", "line 4999"));
        assert_eq!(s, ["one", "two"]);
        // The log plugin holds the file open.
        let mut open = std::fs::OpenOptions::new().append(true).open(dir.path().join(APP_FILE)).unwrap();
        assert!(clear(dir.path()).unwrap().is_empty());
        writeln!(open, "after").unwrap();
        let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, [APP_FILE]);
        assert_eq!(std::fs::read_to_string(dir.path().join(APP_FILE)).unwrap(), "after\n");
        assert_eq!(recent(&dir.path().join("gone")), (vec![], vec![]));
    }
}
