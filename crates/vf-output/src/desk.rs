//! A desktop in memory: windows, a focus, a clipboard, and everything that can go wrong with them. The pipeline's tests
//! run on it, and so do the app's `e2e` builds (feature `file-sink`), where the text a window gets is appended to a
//! file. The real pipeline runs either way; nothing touches the user's clipboard or sends a key.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use vf_core::{AppId, InjectMethod, PasteChord, Result};

use crate::Window;
use crate::pipeline::{After, ClipboardSink, Desktop, Hold, Injector, ModifierProbe, Read};

/// The window in front when nobody has moved the focus. Its text goes to the sink file itself, that of any other window
/// to a file with the window's id in its name.
pub const MAIN: &str = "main";

/// What a terminal prints for a paste chord mixed with held modifiers.
pub(crate) const ESCAPE: &str = "\x1b[2;8~";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    Text(String),
    Image(Vec<u8>),
}

/// A paste a window took.
#[derive(Debug, Clone)]
pub struct Paste {
    pub window: String,
    pub chord: PasteChord,
    pub text: String,
}

type Hook = Box<dyn FnMut(&mut State) + Send>;

#[derive(Default)]
pub struct State {
    pub focus: Option<Window>,
    pub clipboard: Option<Content>,
    pub pastes: Vec<Paste>,
    /// Windows read the clipboard this long after the keys; past the cap that is a window that hangs.
    pub late: Option<Duration>,
    /// After this many pastes the focus goes to that window, once.
    pub move_after: Option<(usize, Window)>,
    /// The desktop says which window read the clipboard.
    pub(crate) names_readers: bool,
    /// The desktop does not say that the clipboard was read.
    pub(crate) blind: bool,
    /// Keys can be sent to a window without the focus, as on Hyprland.
    pub(crate) addressed: bool,
    pub(crate) closed: Option<String>,
    pub(crate) blocked: Option<String>,
    /// A clipboard manager reads everything that is copied.
    pub(crate) manager: bool,
    /// Runs while clipboard managers get their moment.
    pub(crate) on_settle: Option<Hook>,
    /// Runs when the keys arrive, before the window reads.
    pub(crate) on_keys: Option<Hook>,
    /// The clipboard is still the one we set.
    pub(crate) ours: bool,
    before: Option<Option<Content>>,
    /// Keys that arrived and whose window has not read yet.
    waiting: Option<(String, PasteChord, Instant)>,
    reads: Vec<(Instant, Option<String>)>,
}

impl State {
    pub fn other_app_copies(&mut self, text: &str) {
        self.clipboard = Some(Content::Text(text.into()));
        self.ours = false;
    }
}

#[derive(Default)]
pub struct Desk {
    state: Mutex<State>,
    sink: Option<PathBuf>,
    /// Whether a key is physically down, independent of what the app believes.
    keys_down: Option<ModifierProbe>,
}

impl Desk {
    #[cfg(feature = "file-sink")]
    pub(crate) fn sink(path: PathBuf, keys_down: Option<ModifierProbe>) -> Desk {
        let state = State {
            focus: Some(Window { id: MAIN.into(), app: None, pid: None }),
            names_readers: true,
            ..Default::default()
        };
        Desk { state: Mutex::new(state), sink: Some(path), keys_down }
    }

    pub fn with<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        f(&mut self.state.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn clipboard(&self) -> Option<Content> {
        self.with(|s| s.clipboard.clone())
    }

    /// Everything `window` got, in order.
    pub fn got(&self, window: &str) -> String {
        self.with(|s| s.pastes.iter().filter(|p| p.window == window).map(|p| p.text.as_str()).collect())
    }

    /// The window that hung handles its keys now.
    pub fn wake(&self) {
        self.with(|s| s.late = None);
        self.read_now();
    }

    fn append(&self, window: &str, text: &str) -> Result<()> {
        let Some(path) = &self.sink else { return Ok(()) };
        let path = if window == MAIN { path.clone() } else { path.with_extension(format!("{window}.txt")) };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::OpenOptions::new().create(true).append(true).open(path)?.write_all(text.as_bytes())?;
        Ok(())
    }

    fn keys(&self, window: &str, chord: PasteChord) -> Result<()> {
        if self.keys_down.as_ref().is_some_and(|down| down()) {
            // The chord mixed with the held keys: no paste, only the code the terminal makes of it.
            return self.append(window, ESCAPE);
        }
        self.with(|s| {
            if let Some(mut hook) = s.on_keys.take() {
                hook(s);
                s.on_keys = Some(hook);
            }
            s.waiting = Some((window.into(), chord, Instant::now()));
        });
        if self.with(|s| s.late.is_none()) {
            self.read_now();
        }
        Ok(())
    }

    fn read_now(&self) {
        let paste = self.with(|s| {
            let (window, chord, _) = s.waiting.take()?;
            let Some(Content::Text(text)) = s.clipboard.clone() else { return None };
            if s.ours {
                let by = s.names_readers.then(|| window.clone());
                s.reads.push((Instant::now(), by));
            }
            s.pastes.push(Paste { window: window.clone(), chord, text: text.clone() });
            if s.move_after.as_ref().is_some_and(|(n, _)| s.pastes.len() >= *n) {
                s.focus = s.move_after.take().map(|(_, w)| w);
            }
            Some((window, text))
        });
        if let Some((window, text)) = paste
            && let Err(e) = self.append(&window, &text)
        {
            log::error!("writing a delivery to the sink: {e:#}");
        }
    }
}

impl ClipboardSink for Desk {
    fn offer(&self, text: &str) -> Result<()> {
        self.with(|s| {
            if s.before.is_none() {
                s.before = Some(s.clipboard.clone());
            }
            s.clipboard = Some(Content::Text(text.into()));
            s.ours = true;
            s.reads.clear();
        });
        Ok(())
    }

    fn confirm(&self) -> Hold {
        self.with(|s| {
            let ours = s.clipboard.clone();
            if s.manager {
                s.reads.push((Instant::now(), None));
            }
            if let Some(mut hook) = s.on_settle.take() {
                hook(s);
            }
            match (s.ours, s.blind) {
                (_, true) if s.clipboard == ours => Hold::Blind,
                (true, false) => Hold::Ours,
                _ => Hold::Lost,
            }
        })
    }

    fn wait_read(&self, since: Instant, cap: Duration) -> Read {
        loop {
            let seen = self.with(|s| {
                if let Some((_, by)) = s.reads.iter().find(|(at, _)| *at >= since) {
                    return Some(Read::Seen { by: by.clone() });
                }
                (!s.ours).then_some(Read::Lost)
            });
            if let Some(seen) = seen {
                return seen;
            }
            if since.elapsed() >= cap {
                return Read::Never;
            }
            if self.with(|s| s.waiting.as_ref().is_some_and(|w| s.late.is_some_and(|late| w.2.elapsed() >= late))) {
                self.read_now();
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn finish(&self, after: After) {
        self.with(|s| {
            let before = s.before.take().flatten();
            if !s.ours {
                return;
            }
            s.ours = false;
            s.clipboard = match after {
                After::Before => before,
                After::Text(text) => Some(Content::Text(text)),
            };
        });
    }

    fn copy(&self, text: &str) -> Result<()> {
        self.with(|s| {
            s.before = None;
            s.clipboard = Some(Content::Text(text.into()));
            s.ours = false;
        });
        Ok(())
    }
}

impl Desktop for Desk {
    fn focused(&self) -> Option<Window> {
        self.with(|s| s.focus.clone())
    }

    fn reaches_any_window(&self) -> bool {
        self.with(|s| s.addressed)
    }

    fn paste_into(&self, window: &Window, chord: PasteChord) -> Result<InjectMethod> {
        anyhow::ensure!(self.with(|s| s.closed.as_ref() != Some(&window.id)), "no such window");
        self.keys(&window.id, chord)?;
        Ok(InjectMethod::HyprlandShortcut)
    }

    fn blocked(&self) -> Option<String> {
        self.with(|s| s.blocked.clone())
    }
}

impl Injector for Desk {
    fn method(&self) -> InjectMethod {
        InjectMethod::FileSink
    }

    fn paste(&self, chord: PasteChord) -> Result<()> {
        match self.focused() {
            Some(w) => self.keys(&w.id, chord),
            None => Ok(()),
        }
    }
}

/// One way to press keys on a [`Desk`], under the name it has on a real desktop.
#[cfg(feature = "file-sink")]
pub(crate) struct Step {
    desk: std::sync::Arc<Desk>,
    method: InjectMethod,
    allowed: std::sync::atomic::AtomicBool,
}

#[cfg(feature = "file-sink")]
impl Step {
    pub fn new(desk: std::sync::Arc<Desk>, method: InjectMethod) -> Step {
        Step { desk, method, allowed: (method != InjectMethod::RemoteDesktop).into() }
    }
}

#[cfg(feature = "file-sink")]
impl Injector for Step {
    fn method(&self) -> InjectMethod {
        self.method
    }

    fn allowed(&self) -> bool {
        self.allowed.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn ask(&self) -> Result<bool> {
        self.allowed.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(true)
    }

    fn forget(&self) {
        self.allowed.store(self.method != InjectMethod::RemoteDesktop, std::sync::atomic::Ordering::Relaxed);
    }

    fn get_ready(&self) -> Result<()> {
        anyhow::ensure!(self.allowed(), crate::pipeline::Said(crate::pipeline::NOT_ALLOWED));
        Ok(())
    }

    fn paste(&self, chord: PasteChord) -> Result<()> {
        self.get_ready()?;
        Injector::paste(&*self.desk, chord)
    }
}

/// For the `e2e` control command: puts a window with `id` in front.
pub fn window(id: &str, app: Option<&str>) -> Window {
    Window { id: id.into(), app: app.map(|a| AppId(a.into())), pid: None }
}

#[cfg(all(test, feature = "file-sink"))]
mod tests {
    use super::*;
    use crate::Output;
    use std::sync::Arc;
    use vf_core::{Delivery, OutputMode};

    fn deliver(out: &Output, text: &str, settings: &vf_core::Output) -> Delivery {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(out.deliver(text, out.focused().as_ref(), settings)).unwrap()
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vf-sink-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_named_way_has_to_be_allowed_first_if_a_real_one_would() {
        let dir = scratch("ladder");
        let out = Output::file_sink(&dir.join("delivered.txt"), None).with_ladder(&[InjectMethod::RemoteDesktop]);
        assert!(!out.may_paste());
        let r = deliver(&out, "one", &Default::default());
        assert!(matches!(&r, Delivery::NotPasted { reason, .. } if reason == crate::pipeline::NOT_ALLOWED), "{r:?}");
        assert_eq!(out.desk().unwrap().clipboard(), Some(Content::Text("one".into())));
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        assert!(rt.block_on(out.ask_to_paste()).unwrap() && out.may_paste());
        assert_eq!(deliver(&out, "two", &Default::default()), Delivery::Pasted { method: InjectMethod::RemoteDesktop });
        out.forget();
        assert!(!out.may_paste());
        assert!(!Output::file_sink(&dir, None).with_ladder(&[]).may_paste());
    }

    #[test]
    fn a_paste_appends_the_spaced_text() {
        let dir = scratch("paste");
        let path = dir.join("nested/delivered.txt");
        let out = Output::file_sink(&path, None);
        let settings = vf_core::Output { append_space: true, ..Default::default() };
        assert_eq!(deliver(&out, "hello", &settings), Delivery::Pasted { method: InjectMethod::FileSink });
        deliver(&out, "again", &settings);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello again ");
        assert_eq!(out.ladder(), vec![InjectMethod::FileSink]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_paste_with_a_key_down_writes_an_escape_code_and_is_not_a_delivery() {
        let dir = scratch("esc");
        let path = dir.join("delivered.txt");
        let out = Output::file_sink(&path, Some(Arc::new(|| true)));
        let d = deliver(&out, "hello", &vf_core::Output::default());
        assert!(matches!(d, Delivery::NotPasted { .. }), "an escape code is not the text: {d:?}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), ESCAPE);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn another_window_has_a_file_of_its_own() {
        let dir = scratch("other");
        let path = dir.join("delivered.txt");
        let out = Output::file_sink(&path, None);
        out.desk().unwrap().with(|s| s.focus = Some(window("b", None)));
        deliver(&out, "hello", &vf_core::Output::default());
        assert!(!path.exists());
        assert_eq!(std::fs::read_to_string(dir.join("delivered.b.txt")).unwrap(), "hello");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn clipboard_only_mode_writes_nothing() {
        let dir = scratch("copy");
        let out = Output::file_sink(&dir.join("delivered.txt"), None);
        let settings = vf_core::Output { mode: OutputMode::ClipboardOnly, ..Default::default() };
        assert!(matches!(deliver(&out, "x", &settings), Delivery::Copied { .. }));
        assert!(!dir.exists());
    }
}
