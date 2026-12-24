//! `file-sink` feature (the app's `e2e` builds): the clipboard, paste chord and typing all write to one file instead
//! of the desktop, so a headless instance runs the real delivery pipeline (spacing, modifier wait, grace, timings)
//! without touching the user's clipboard or sending a key.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use vf_core::{InjectMethod, PasteChord, Result};

use crate::pipeline::{ClipboardSink, Injector, Typer};

/// Appends `text` to `path`, creating it and its directory. One `write` per delivery, no separator added.
fn append(path: &Path, text: &str) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    f.write_all(text.as_bytes())?;
    Ok(())
}

/// An in-process clipboard: holds the text the "paste" will write. Never reads or writes the desktop clipboard.
#[derive(Default)]
pub(crate) struct MemClipboard {
    text: Mutex<String>,
}

impl ClipboardSink for MemClipboard {
    fn set_transient(&self, text: &str, _restore: bool) -> Result<()> {
        *self.text.lock().unwrap_or_else(|e| e.into_inner()) = text.to_owned();
        Ok(())
    }
    fn arm(&self, _chord_at: Instant) {}
    fn disarm(&self) {}
    fn copy(&self, text: &str) -> Result<()> {
        self.set_transient(text, false)
    }
}

/// The "paste chord": appends what is on the [`MemClipboard`] to the sink file.
pub(crate) struct FileInjector {
    pub clip: Arc<MemClipboard>,
    pub path: PathBuf,
}

impl Injector for FileInjector {
    fn method(&self) -> InjectMethod {
        InjectMethod::FileSink
    }
    fn paste(&self, _chord: PasteChord) -> Result<()> {
        let text = self.clip.text.lock().unwrap_or_else(|e| e.into_inner()).clone();
        append(&self.path, &text)
    }
}

pub(crate) struct FileTyper {
    pub path: PathBuf,
}

impl Typer for FileTyper {
    fn type_text(&self, text: &str) -> Result<InjectMethod> {
        append(&self.path, text)?;
        Ok(InjectMethod::FileSink)
    }
}

#[cfg(test)]
mod tests {
    use crate::Output;
    use vf_core::{Delivery, InjectMethod, OutputMode};

    fn rt() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
    }

    #[test]
    fn paste_appends_the_spaced_text_and_reports_file_sink() {
        let dir = std::env::temp_dir().join(format!("vf-sink-{}-paste", std::process::id()));
        let path = dir.join("nested/delivered.txt");
        let _ = std::fs::remove_dir_all(&dir);
        let out = Output::file_sink(&path).with_grace(std::time::Duration::ZERO);
        let settings = vf_core::Output { append_space: true, ..Default::default() };
        let rt = rt();
        let d = rt.block_on(out.deliver("hello", None, &settings)).unwrap();
        assert_eq!(d, Delivery::Pasted { method: InjectMethod::FileSink });
        rt.block_on(out.deliver("again", None, &settings)).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello again ");
        assert_eq!(out.ladder(), vec![InjectMethod::FileSink]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn type_mode_types_into_the_file() {
        let path = std::env::temp_dir().join(format!("vf-sink-{}-type.txt", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let out = Output::file_sink(&path).with_grace(std::time::Duration::ZERO);
        let settings = vf_core::Output { mode: OutputMode::Type, ..Default::default() };
        let d = rt().block_on(out.deliver("héllo 東京", None, &settings)).unwrap();
        assert_eq!(d, Delivery::Typed { method: InjectMethod::FileSink });
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "héllo 東京");
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn clipboard_only_mode_writes_nothing() {
        let path = std::env::temp_dir().join(format!("vf-sink-{}-copy.txt", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let out = Output::file_sink(&path).with_grace(std::time::Duration::ZERO);
        let settings = vf_core::Output { mode: OutputMode::ClipboardOnly, ..Default::default() };
        let d = rt().block_on(out.deliver("x", None, &settings)).unwrap();
        assert!(matches!(d, Delivery::Copied { .. }));
        assert!(!path.exists());
    }
}
