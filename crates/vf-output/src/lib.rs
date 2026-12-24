mod pipeline;
mod restore;
pub mod selection;
#[cfg(feature = "file-sink")]
mod sink;

mod arboard_clip;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

use std::sync::Arc;
use std::time::Duration;

use vf_core::{AppId, Capabilities, Delivery, PasteChord, Result};

#[cfg(target_os = "linux")]
pub use linux::typing::{Chunk as TypingChunk, plan as typing_plan};
pub use pipeline::{ClipboardSink, Injector, ModifierProbe, Typer};

/// Grace after the hotkey's modifiers are released, before the chord is sent.
pub const MODIFIER_GRACE: Duration = Duration::from_millis(150);
/// Longest wait for the target to read the pasted text before the previous clipboard comes back.
pub const RESTORE_CAP: Duration = Duration::from_millis(1500);

pub struct Output {
    inner: Arc<pipeline::Pipeline>,
}

impl Output {
    pub fn new(caps: &Capabilities) -> Output {
        let (clipboard, injectors) = platform_parts(caps);
        Output {
            inner: Arc::new(pipeline::Pipeline {
                clipboard,
                injectors,
                typer: platform_typer(caps),
                probe: None,
                grace: MODIFIER_GRACE,
                platform_block: platform_block(),
            }),
        }
    }

    /// `file-sink` only: delivers into `path` (appended) instead of the desktop. The clipboard is in-process, the
    /// paste chord appends the clipboard text, `OutputMode::Type` appends directly; both report
    /// `InjectMethod::FileSink`.
    #[cfg(feature = "file-sink")]
    pub fn file_sink(path: &std::path::Path) -> Output {
        let clip = Arc::new(sink::MemClipboard::default());
        let injector = sink::FileInjector { clip: clip.clone(), path: path.to_path_buf() };
        Output {
            inner: Arc::new(pipeline::Pipeline {
                clipboard: clip,
                injectors: vec![Arc::new(injector)],
                typer: Some(Arc::new(sink::FileTyper { path: path.to_path_buf() })),
                probe: None,
                grace: MODIFIER_GRACE,
                platform_block: || None,
            }),
        }
    }

    /// Reports whether any hotkey modifier is still held; `deliver` waits for it to clear before the grace.
    pub fn with_modifier_probe(self, probe: ModifierProbe) -> Output {
        let mut p = Arc::try_unwrap(self.inner).unwrap_or_else(|a| a.as_ref().clone());
        p.probe = Some(probe);
        Output { inner: Arc::new(p) }
    }

    pub fn with_grace(self, grace: Duration) -> Output {
        let mut p = Arc::try_unwrap(self.inner).unwrap_or_else(|a| a.as_ref().clone());
        p.grace = grace;
        Output { inner: Arc::new(p) }
    }

    /// The injector methods in ladder order.
    pub fn ladder(&self) -> Vec<vf_core::InjectMethod> {
        self.inner.injectors.iter().map(|i| i.method()).collect()
    }

    /// Sets CLIPBOARD and PRIMARY, waits for modifiers to be released, sends the paste chord through the first
    /// working injector, then restores the previous clipboard. In `OutputMode::Type` it types the text instead and
    /// pastes only if no typing method works. Never sends Enter (R17).
    pub async fn deliver(&self, text: &str, app: Option<&AppId>, settings: &vf_core::Output) -> Result<Delivery> {
        let inner = self.inner.clone();
        let text = text.to_owned();
        let app = app.cloned();
        let settings = settings.clone();
        tokio::task::spawn_blocking(move || inner.deliver(&text, app.as_ref(), &settings)).await?
    }

    /// Puts `text` on the clipboard only.
    pub async fn copy(&self, text: &str) -> Result<()> {
        let inner = self.inner.clone();
        let text = text.to_owned();
        tokio::task::spawn_blocking(move || inner.clipboard.copy(&text)).await?
    }
}

/// The paste chord for `app`: its override, else the setting, else the platform default for `Auto`.
pub fn resolve_chord(settings: &vf_core::Output, app: Option<&AppId>) -> PasteChord {
    let over = app
        .and_then(|app| settings.per_app.iter().find(|o| o.app.0.eq_ignore_ascii_case(&app.0)).and_then(|o| o.chord));
    match over.filter(|c| *c != PasteChord::Auto).unwrap_or(settings.chord) {
        PasteChord::Auto => default_chord(),
        c => c,
    }
}

fn default_chord() -> PasteChord {
    if cfg!(target_os = "macos") {
        PasteChord::CmdV
    } else if cfg!(target_os = "windows") {
        PasteChord::CtrlV
    } else {
        PasteChord::ShiftInsert
    }
}

/// The focused window's app id (wlr-foreign-toplevel, X11 WM_CLASS, bundle id, exe name).
pub fn focused_app() -> Option<AppId> {
    #[cfg(target_os = "linux")]
    return linux::focused_app();
    #[cfg(target_os = "macos")]
    return macos::focused_app();
    #[cfg(target_os = "windows")]
    return windows::focused_app();
    #[allow(unreachable_code, reason = "fallback for targets without a cfg branch above")]
    None
}

/// The text the user has selected (PRIMARY on Linux), trimmed and capped at
/// [`selection::MAX_CHARS`]; `None` when there is none or it takes longer than [`selection::TIMEOUT`].
/// macOS and Windows return `None` for now.
pub fn read_selection() -> Option<String> {
    selection::read()
}

#[cfg(target_os = "linux")]
fn platform_parts(caps: &Capabilities) -> (Arc<dyn ClipboardSink>, Vec<Arc<dyn Injector>>) {
    linux::parts(caps)
}

#[cfg(target_os = "macos")]
fn platform_parts(_caps: &Capabilities) -> (Arc<dyn ClipboardSink>, Vec<Arc<dyn Injector>>) {
    (Arc::new(arboard_clip::ArboardClipboard::new()), vec![Arc::new(macos::CgEventInjector)])
}

#[cfg(target_os = "windows")]
fn platform_parts(_caps: &Capabilities) -> (Arc<dyn ClipboardSink>, Vec<Arc<dyn Injector>>) {
    (Arc::new(arboard_clip::ArboardClipboard::new()), vec![Arc::new(windows::SendInputInjector)])
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn platform_parts(_caps: &Capabilities) -> (Arc<dyn ClipboardSink>, Vec<Arc<dyn Injector>>) {
    (Arc::new(arboard_clip::ArboardClipboard::new()), vec![])
}

/// Types text for `OutputMode::Type`; `None` where no typing method is built.
fn platform_typer(caps: &Capabilities) -> Option<Arc<dyn Typer>> {
    let _ = caps;
    #[cfg(target_os = "linux")]
    return Some(Arc::new(linux::typing::LinuxTyper::new(caps)));
    #[cfg(target_os = "macos")]
    return Some(Arc::new(macos::CgEventTyper));
    #[cfg(target_os = "windows")]
    return Some(Arc::new(windows::SendInputTyper));
    #[allow(unreachable_code, reason = "fallback for targets without a cfg branch above")]
    None
}

/// A reason the foreground window cannot receive injected keys (Windows UIPI).
fn platform_block() -> fn() -> Option<String> {
    #[cfg(target_os = "windows")]
    return windows::foreground_blocked;
    #[allow(unreachable_code, reason = "fallback for targets without a cfg branch above")]
    || None
}

#[cfg(test)]
mod tests {
    use super::*;
    use vf_core::AppOverride;

    fn over(app: &str, chord: Option<PasteChord>) -> AppOverride {
        AppOverride { app: AppId(app.into()), chord, cleanup: None, style: None, prompt: None }
    }

    fn app(id: &str) -> AppId {
        AppId(id.into())
    }

    #[test]
    fn auto_resolves_to_platform_default() {
        let s = vf_core::Output::default();
        assert_eq!(resolve_chord(&s, None), default_chord());
        #[cfg(target_os = "linux")]
        assert_eq!(resolve_chord(&s, None), PasteChord::ShiftInsert);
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
        assert_eq!(resolve_chord(&s, Some(&app("foot"))), default_chord());
    }
}
