use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::anyhow;
use arboard::{Clipboard, ImageData};
use vf_core::Result;

use crate::pipeline::{After, ClipboardSink, Hold, Read};
use crate::restore::Pending;

/// Gives clipboard managers a moment to read, or to take the text over.
const SETTLE: Duration = Duration::from_millis(20);

/// The OS clipboard through arboard (X11, macOS, Windows). Nothing here says when the text was read, so what was there
/// before comes back after 1.5 s, and only if the clipboard still holds our text.
pub(crate) struct ArboardClipboard {
    state: Arc<Mutex<State>>,
}

struct State {
    clipboard: Option<Clipboard>,
    /// Our text of the paste that runs, or that waits to restore.
    transient: Option<String>,
    before: Option<Before>,
    /// Tells a restore that another paste has started since.
    generation: u64,
}

#[derive(Clone)]
enum Before {
    Nothing,
    Text(String),
    Image(ImageData<'static>),
}

impl ArboardClipboard {
    pub fn new() -> ArboardClipboard {
        ArboardClipboard {
            state: Arc::new(Mutex::new(State { clipboard: None, transient: None, before: None, generation: 0 })),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl State {
    fn clipboard(&mut self) -> Result<&mut Clipboard> {
        if self.clipboard.is_none() {
            self.clipboard = Some(Clipboard::new().map_err(|e| anyhow!("clipboard unavailable: {e}"))?);
        }
        Ok(self.clipboard.as_mut().expect("opened"))
    }

    fn read(&mut self) -> Result<Before> {
        let cb = self.clipboard()?;
        Ok(match cb.get_text() {
            Ok(text) => Before::Text(text),
            Err(_) => cb.get_image().map_or(Before::Nothing, Before::Image),
        })
    }

    fn has(&mut self, text: Option<&str>) -> bool {
        text.is_some() && self.clipboard().ok().and_then(|cb| cb.get_text().ok()).as_deref() == text
    }

    fn put(&mut self, before: Before) -> Result<()> {
        match before {
            Before::Nothing => self.clipboard()?.clear()?,
            Before::Text(text) => self.write(&text, false)?,
            Before::Image(image) => self.clipboard()?.set_image(image)?,
        }
        Ok(())
    }

    fn write(&mut self, text: &str, sensitive: bool) -> Result<()> {
        let cb = self.clipboard()?;
        set_text(cb, text, sensitive)
    }
}

#[cfg(target_os = "linux")]
fn set_text(cb: &mut Clipboard, text: &str, sensitive: bool) -> Result<()> {
    use arboard::SetExtLinux;
    let set = cb.set();
    let set = if sensitive { set.exclude_from_history() } else { set };
    set.text(text).map_err(|e| anyhow!("could not set the clipboard: {e}"))
}

#[cfg(target_os = "macos")]
fn set_text(cb: &mut Clipboard, text: &str, sensitive: bool) -> Result<()> {
    use arboard::SetExtApple;
    let set = cb.set();
    let set = if sensitive { set.exclude_from_history() } else { set };
    set.text(text).map_err(|e| anyhow!("could not set the clipboard: {e}"))
}

#[cfg(target_os = "windows")]
fn set_text(cb: &mut Clipboard, text: &str, sensitive: bool) -> Result<()> {
    use arboard::SetExtWindows;
    let set = cb.set();
    let set = if sensitive { set.exclude_from_history().exclude_from_cloud().exclude_from_monitoring() } else { set };
    set.text(text).map_err(|e| anyhow!("could not set the clipboard: {e}"))
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn set_text(cb: &mut Clipboard, text: &str, _sensitive: bool) -> Result<()> {
    cb.set_text(text).map_err(|e| anyhow!("could not set the clipboard: {e}"))
}

impl ClipboardSink for ArboardClipboard {
    fn offer(&self, text: &str) -> Result<()> {
        let mut st = self.lock();
        st.generation += 1;
        // `before` is still set while a paste runs, and while the last one waits to restore.
        let ours = st.transient.clone();
        if st.before.is_none() || !st.has(ours.as_deref()) {
            st.before = Some(st.read()?);
        }
        st.write(text, true)?;
        st.transient = Some(text.to_owned());
        Ok(())
    }

    fn confirm(&self) -> Hold {
        std::thread::sleep(SETTLE);
        let mut st = self.lock();
        let ours = st.transient.clone();
        if st.has(ours.as_deref()) { Hold::Blind } else { Hold::Lost }
    }

    fn wait_read(&self, _since: Instant, _cap: Duration) -> Read {
        Read::Never
    }

    fn finish(&self, after: After) {
        let generation = self.lock().generation;
        let state = self.state.clone();
        let pending = Pending::new(after, Instant::now(), None);
        std::thread::spawn(move || {
            std::thread::sleep(pending.deadline().saturating_duration_since(Instant::now()));
            let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
            if st.generation != generation {
                return;
            }
            let (before, ours) = (st.before.take(), st.transient.take());
            if !st.has(ours.as_deref()) {
                return;
            }
            let next = match pending.into_next() {
                After::Before => before.unwrap_or(Before::Nothing),
                After::Text(text) => Before::Text(text),
            };
            if let Err(e) = st.put(next) {
                log::warn!("restoring the clipboard: {e:#}");
            }
        });
    }

    fn copy(&self, text: &str) -> Result<()> {
        let mut st = self.lock();
        st.generation += 1;
        (st.before, st.transient) = (None, None);
        st.write(text, false)
    }
}
