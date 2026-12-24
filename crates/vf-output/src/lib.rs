//! Text to the window the user spoke to, or to the clipboard with a reason. `pipeline` decides, the rest is how each
//! desktop does it.

#[cfg(any(test, target_os = "windows"))]
mod admin;
#[cfg(any(test, target_os = "macos"))]
mod layout;
mod pipeline;
mod restore;
mod terminal;

mod arboard_clip;
#[cfg(any(test, feature = "file-sink"))]
pub mod desk;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

use std::sync::Arc;

use vf_core::{AppId, Capabilities, Delivery, InjectMethod, PasteChord, Result};

use pipeline::{ClipboardSink, Desktop, Injector, Pipeline};
pub use pipeline::{HANDS_WAIT, KeysNotice, ModifierProbe};

/// A window text can be pasted into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    /// Tells it from every other window. Where a desktop has no such thing it is the app's id, so two windows of one
    /// app look the same.
    pub id: String,
    pub app: Option<AppId>,
    /// The process that owns it, where the desktop says so: Hyprland and X11.
    pub pid: Option<u32>,
}

impl Window {
    /// The process of this window if it is a terminal.
    pub fn terminal(&self) -> Option<u32> {
        self.pid.filter(|_| self.app.as_ref().is_some_and(terminal::is_terminal))
    }
}

/// Where the desktop's permission to paste is kept between runs: a token, which each use replaces.
pub trait PasteMemory: Send + Sync {
    fn token(&self) -> Option<String>;
    /// `None`: the permission is gone.
    fn keep(&self, token: Option<&str>);
}

/// Keeps nothing. For tests, examples, and desktops that need no permission.
pub struct Forgets;

impl PasteMemory for Forgets {
    fn token(&self) -> Option<String> {
        None
    }
    fn keep(&self, _: Option<&str>) {}
}

/// Whether this build can press the paste keys by `method`. What is not built must never be offered.
pub fn built(method: InjectMethod) -> bool {
    #[cfg(target_os = "linux")]
    return linux::built(method);
    #[cfg(target_os = "macos")]
    return method == InjectMethod::MacCgEvent;
    #[cfg(target_os = "windows")]
    return method == InjectMethod::WinSendInput;
}

#[derive(Clone)]
pub struct Output {
    inner: Pipeline,
    #[cfg(feature = "file-sink")]
    desk: Option<Arc<desk::Desk>>,
}

impl Output {
    pub fn new(caps: &Capabilities, memory: Arc<dyn PasteMemory>) -> Output {
        let (clipboard, desktop, injectors) = platform_parts(caps, memory);
        Output {
            inner: Pipeline { clipboard, desktop, injectors, probe: None, notice: None },
            #[cfg(feature = "file-sink")]
            desk: None,
        }
    }

    /// `file-sink` only: delivers to a desktop in memory, whose windows append what they get to `path`. See [`desk`].
    /// A paste while `keys_down` is true writes an escape code, as a terminal would.
    #[cfg(feature = "file-sink")]
    pub fn file_sink(path: &std::path::Path, keys_down: Option<ModifierProbe>) -> Output {
        let desk = Arc::new(desk::Desk::sink(path.to_path_buf(), keys_down));
        Output {
            inner: Pipeline {
                clipboard: desk.clone(),
                desktop: desk.clone(),
                injectors: vec![desk.clone()],
                probe: None,
                notice: None,
            },
            desk: Some(desk),
        }
    }

    /// `file-sink` only: the desktop in memory takes keys by `methods` and by nothing else, as a real one would. One the
    /// user has to agree to starts without permission, and [`Output::ask_to_paste`] gives it.
    #[cfg(feature = "file-sink")]
    pub fn with_ladder(mut self, methods: &[InjectMethod]) -> Output {
        if let Some(desk) = &self.desk {
            let step = |&m: &InjectMethod| Arc::new(desk::Step::new(desk.clone(), m)) as Arc<dyn Injector>;
            self.inner.injectors = methods.iter().map(step).collect();
        }
        self
    }

    /// The desktop behind [`Output::file_sink`].
    #[cfg(feature = "file-sink")]
    pub fn desk(&self) -> Option<&Arc<desk::Desk>> {
        self.desk.as_ref()
    }

    /// Reports whether a hand may still be on the hotkey; a paste waits for it to let go.
    pub fn with_modifier_probe(mut self, probe: ModifierProbe) -> Output {
        self.inner.probe = Some(probe);
        self
    }

    /// Tells whoever listens for the hotkey which keys are the app's own.
    pub fn with_keys_notice(mut self, notice: KeysNotice) -> Output {
        self.inner.notice = Some(notice);
        self
    }

    /// The injector methods in ladder order.
    pub fn ladder(&self) -> Vec<InjectMethod> {
        self.inner.injectors.iter().map(|i| i.method()).collect()
    }

    /// Whether a paste can work now. False while the user has not agreed to the only way there is, or while nothing
    /// says which of the user's layouts is on.
    pub fn may_paste(&self) -> bool {
        self.inner.injectors.iter().any(|i| i.allowed() && i.knows_the_keys())
    }

    /// Has the desktop ask the user whether VoiceFlow may paste, and waits for the answer. Only for a click on a button
    /// that says so.
    pub async fn ask_to_paste(&self) -> Result<bool> {
        let injectors = self.inner.injectors.clone();
        tokio::task::spawn_blocking(move || match injectors.iter().find(|i| !i.allowed()) {
            Some(injector) => injector.ask(),
            None => Ok(!injectors.is_empty()),
        })
        .await?
    }

    /// Gives the permission back, for "Erase everything". The kept token is the caller's to delete, after this: from here
    /// on nothing puts one back until the user is asked again.
    pub fn forget(&self) {
        self.inner.injectors.iter().for_each(|i| i.forget());
    }

    /// Starts what a paste needs time for, while the text is still being made. An error can wait for the paste.
    pub fn get_ready(&self) {
        let inner = self.inner.clone();
        std::thread::spawn(move || drop(inner.get_ready()));
    }

    /// The window that has the focus; `None` when none has, or the desktop does not say.
    pub fn focused(&self) -> Option<Window> {
        self.inner.desktop.focused()
    }

    /// Pastes `text` into `target`, the window that had the focus when the user finished speaking, or leaves it on the
    /// clipboard and says why. A long text goes into a terminal in parts. Never sends Enter (R17).
    pub async fn deliver(&self, text: &str, target: Option<&Window>, settings: &vf_core::Output) -> Result<Delivery> {
        let (inner, text, target, settings) = (self.inner.clone(), text.to_owned(), target.cloned(), settings.clone());
        tokio::task::spawn_blocking(move || inner.deliver(&text, target.as_ref(), &settings)).await?
    }

    /// For a caller that waited [`HANDS_WAIT`] itself: the text goes on the clipboard instead.
    pub async fn keys_held(&self, text: &str, target: Option<&Window>, settings: &vf_core::Output) -> Result<Delivery> {
        let (inner, text, target, settings) = (self.inner.clone(), text.to_owned(), target.cloned(), settings.clone());
        tokio::task::spawn_blocking(move || inner.keys_held(&text, target.as_ref(), &settings)).await?
    }

    /// Puts `text` on the clipboard only.
    pub async fn copy(&self, text: &str) -> Result<()> {
        let (inner, text) = (self.inner.clone(), text.to_owned());
        tokio::task::spawn_blocking(move || inner.clipboard.copy(&text)).await?
    }
}

/// The paste chord for `app`: its override, else the setting, else what that kind of app listens to.
pub fn resolve_chord(settings: &vf_core::Output, app: Option<&AppId>) -> PasteChord {
    let over = app
        .and_then(|app| settings.per_app.iter().find(|o| o.app.0.eq_ignore_ascii_case(&app.0)).and_then(|o| o.chord));
    match over.filter(|c| *c != PasteChord::Auto).unwrap_or(settings.chord) {
        PasteChord::Auto if cfg!(target_os = "macos") => PasteChord::CmdV,
        PasteChord::Auto if app.is_some_and(terminal::is_terminal) => PasteChord::CtrlShiftV,
        PasteChord::Auto => PasteChord::CtrlV,
        c => c,
    }
}

type Parts = (Arc<dyn ClipboardSink>, Arc<dyn Desktop>, Vec<Arc<dyn Injector>>);

#[cfg(target_os = "linux")]
fn platform_parts(caps: &Capabilities, memory: Arc<dyn PasteMemory>) -> Parts {
    linux::parts(caps, memory)
}

#[cfg(target_os = "macos")]
fn platform_parts(_caps: &Capabilities, _memory: Arc<dyn PasteMemory>) -> Parts {
    (Arc::new(arboard_clip::ArboardClipboard::new()), Arc::new(macos::Mac), vec![Arc::new(macos::CgEventInjector)])
}

#[cfg(target_os = "windows")]
fn platform_parts(_caps: &Capabilities, _memory: Arc<dyn PasteMemory>) -> Parts {
    (
        Arc::new(arboard_clip::ArboardClipboard::new()),
        Arc::new(windows::Win),
        vec![Arc::new(windows::SendInputInjector)],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use vf_core::AppOverride;

    fn over(app: &str, chord: Option<PasteChord>) -> AppOverride {
        AppOverride { app: AppId(app.into()), chord, cleanup: None, style: None }
    }

    fn app(id: &str) -> AppId {
        AppId(id.into())
    }

    #[test]
    fn setting_chord_applies_without_override() {
        let s = vf_core::Output { chord: PasteChord::CtrlV, per_app: vec![over("foot", None)], ..Default::default() };
        assert_eq!(resolve_chord(&s, None), PasteChord::CtrlV);
        assert_eq!(resolve_chord(&s, Some(&app("firefox"))), PasteChord::CtrlV);
        assert_eq!(resolve_chord(&s, Some(&app("foot"))), PasteChord::CtrlV, "override without a chord");
    }

    #[test]
    fn app_override_wins_case_insensitively() {
        let s = vf_core::Output {
            chord: PasteChord::CtrlV,
            per_app: vec![over("foot", Some(PasteChord::ShiftInsert)), over("Code", Some(PasteChord::CtrlShiftV))],
            ..Default::default()
        };
        assert_eq!(resolve_chord(&s, Some(&app("foot"))), PasteChord::ShiftInsert);
        assert_eq!(resolve_chord(&s, Some(&app("code"))), PasteChord::CtrlShiftV);
        assert_eq!(resolve_chord(&s, Some(&app("kitty"))), PasteChord::CtrlV);
    }

    #[test]
    fn auto_override_falls_back_to_setting_then_default() {
        let mut s = vf_core::Output {
            chord: PasteChord::CtrlShiftV,
            per_app: vec![over("foot", Some(PasteChord::Auto))],
            ..Default::default()
        };
        assert_eq!(resolve_chord(&s, Some(&app("foot"))), PasteChord::CtrlShiftV);
        s.chord = PasteChord::Auto;
        assert_ne!(resolve_chord(&s, Some(&app("foot"))), PasteChord::Auto);
    }

    #[test]
    fn only_a_terminal_with_a_known_process_counts() {
        let w = |id: &str, pid| Window { id: "1".into(), app: Some(app(id)), pid };
        assert_eq!(w("foot", Some(7)).terminal(), Some(7));
        assert_eq!(w("foot", None).terminal(), None);
        assert_eq!(w("code", Some(7)).terminal(), None);
        assert_eq!(Window { id: "1".into(), app: None, pid: Some(7) }.terminal(), None);
    }

    #[test]
    fn terminals_get_ctrl_shift_v_and_the_rest_ctrl_v() {
        let s = vf_core::Output::default();
        let mac = cfg!(target_os = "macos").then_some(PasteChord::CmdV);
        for id in ["foot", "kitty", "Alacritty", "com.mitchellh.ghostty", "org.wezfurlong.wezterm"] {
            assert_eq!(resolve_chord(&s, Some(&app(id))), mac.unwrap_or(PasteChord::CtrlShiftV), "{id}");
        }
        assert_eq!(resolve_chord(&s, Some(&app("firefox"))), mac.unwrap_or(PasteChord::CtrlV));
        assert_eq!(resolve_chord(&s, None), mac.unwrap_or(PasteChord::CtrlV));
    }
}
