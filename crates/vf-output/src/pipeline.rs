use std::sync::Arc;
use std::time::{Duration, Instant};

use vf_core::{AppId, Delivery, InjectMethod, OutputMode, PasteChord, Result};

/// Returns true while a hand may still be on the hotkey.
pub type ModifierProbe = Arc<dyn Fn() -> bool + Send + Sync>;

/// Past this the paste is given up: the text stays on the clipboard rather than mixing with held keys.
const HANDS_WAIT_CAP: Duration = Duration::from_secs(2);

pub trait ClipboardSink: Send + Sync {
    /// Puts `text` on CLIPBOARD and PRIMARY, marked sensitive. With `restore`, remembers what was there before.
    fn set_transient(&self, text: &str, restore: bool) -> Result<()>;
    /// The chord went out at `chord_at`: restore the remembered clipboard once the target has read it, capped at
    /// 1.5 s.
    fn arm(&self, chord_at: Instant);
    /// No chord was sent: leave `text` on the clipboard and forget the remembered contents.
    fn disarm(&self);
    /// Puts `text` on CLIPBOARD and PRIMARY to stay.
    fn copy(&self, text: &str) -> Result<()>;
}

/// Types text as keystrokes into the focused window without touching the clipboard.
pub trait Typer: Send + Sync {
    /// Types `text` exactly (a newline only where the text has one, never an added Enter) and returns the method
    /// that worked, or why none did.
    fn type_text(&self, text: &str) -> Result<InjectMethod>;
}

pub trait Injector: Send + Sync {
    fn method(&self) -> InjectMethod;
    /// Sends `chord` (never `Auto`) to the focused window. Only the chord's keys, never Enter.
    fn paste(&self, chord: PasteChord) -> Result<()>;
}

#[derive(Clone)]
pub(crate) struct Pipeline {
    pub clipboard: Arc<dyn ClipboardSink>,
    pub injectors: Vec<Arc<dyn Injector>>,
    pub typer: Option<Arc<dyn Typer>>,
    pub probe: Option<ModifierProbe>,
    pub platform_block: fn() -> Option<String>,
}

impl Pipeline {
    pub fn deliver(&self, text: &str, app: Option<&AppId>, settings: &vf_core::Output) -> Result<Delivery> {
        let text = spaced(text, settings);
        if settings.mode == OutputMode::ClipboardOnly {
            self.clipboard.copy(&text)?;
            return Ok(Delivery::Copied { reason: "clipboard-only mode".into() });
        }
        if let Some(reason) = (self.platform_block)() {
            self.clipboard.copy(&text)?;
            return Ok(Delivery::Copied { reason });
        }
        // Before the clipboard is touched: whatever the user copies while we wait must not be pasted, or lost.
        if !self.hands_off() {
            self.clipboard.copy(&text)?;
            return Ok(Delivery::Copied { reason: "the hotkey was still held down".into() });
        }
        if settings.mode == OutputMode::Type {
            let typed = match &self.typer {
                Some(typer) => typer.type_text(&text),
                None => Err(anyhow::anyhow!("no typing method on this platform")),
            };
            match typed {
                Ok(method) => return Ok(Delivery::Typed { method }),
                Err(e) => log::warn!("typing unavailable: {e:#}"),
            }
        }
        let chord = crate::resolve_chord(settings, app);
        self.clipboard.set_transient(&text, settings.restore_clipboard)?;
        let mut errors = Vec::new();
        let chord_at = Instant::now();
        for injector in &self.injectors {
            match injector.paste(chord) {
                Ok(()) => {
                    self.clipboard.arm(chord_at);
                    return Ok(Delivery::Pasted { method: injector.method() });
                }
                Err(e) => {
                    log::warn!("paste via {:?} failed: {e:#}", injector.method());
                    errors.push(format!("{:?}: {e:#}", injector.method()));
                }
            }
        }
        self.clipboard.disarm();
        let reason = if errors.is_empty() { "no paste injector available".into() } else { errors.join("; ") };
        Ok(Delivery::Copied { reason })
    }

    /// Waits until no hand is on the hotkey; false when that never happened.
    fn hands_off(&self) -> bool {
        let Some(on_keys) = &self.probe else { return true };
        let start = Instant::now();
        while on_keys() {
            if start.elapsed() >= HANDS_WAIT_CAP {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        true
    }
}

/// `prepend_space`/`append_space` applied once: never a doubled space, nothing added to empty text.
fn spaced(text: &str, settings: &vf_core::Output) -> String {
    if text.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(text.len() + 2);
    if settings.prepend_space && !text.starts_with(char::is_whitespace) {
        out.push(' ');
    }
    out.push_str(text);
    if settings.append_space && !text.ends_with(char::is_whitespace) {
        out.push(' ');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::anyhow;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    use vf_core::AppOverride;

    #[derive(Default)]
    struct FakeClip {
        log: Mutex<Vec<String>>,
    }

    impl ClipboardSink for FakeClip {
        fn set_transient(&self, text: &str, restore: bool) -> Result<()> {
            self.log.lock().unwrap().push(format!("set:{text}:{restore}"));
            Ok(())
        }
        fn arm(&self, _: Instant) {
            self.log.lock().unwrap().push("arm".into());
        }
        fn disarm(&self) {
            self.log.lock().unwrap().push("disarm".into());
        }
        fn copy(&self, text: &str) -> Result<()> {
            self.log.lock().unwrap().push(format!("copy:{text}"));
            Ok(())
        }
    }

    struct FakeInjector {
        method: InjectMethod,
        works: bool,
        sent: Mutex<Vec<PasteChord>>,
    }

    impl FakeInjector {
        fn new(method: InjectMethod, works: bool) -> Arc<FakeInjector> {
            Arc::new(FakeInjector { method, works, sent: Mutex::new(Vec::new()) })
        }
    }

    impl Injector for FakeInjector {
        fn method(&self) -> InjectMethod {
            self.method
        }
        fn paste(&self, chord: PasteChord) -> Result<()> {
            self.sent.lock().unwrap().push(chord);
            if self.works { Ok(()) } else { Err(anyhow!("unavailable")) }
        }
    }

    fn pipeline(clip: Arc<FakeClip>, injectors: Vec<Arc<dyn Injector>>) -> Pipeline {
        Pipeline { clipboard: clip, injectors, typer: None, probe: None, platform_block: || None }
    }

    fn log(clip: &FakeClip) -> Vec<String> {
        clip.log.lock().unwrap().clone()
    }

    #[test]
    fn ladder_falls_through_to_first_working_injector() {
        let clip = Arc::new(FakeClip::default());
        let a = FakeInjector::new(InjectMethod::VirtualKeyboard, false);
        let b = FakeInjector::new(InjectMethod::Uinput, true);
        let c = FakeInjector::new(InjectMethod::WtypeBin, true);
        let p = pipeline(clip.clone(), vec![a.clone(), b.clone(), c.clone()]);
        let d = p.deliver("hi", None, &vf_core::Output::default()).unwrap();
        assert_eq!(d, Delivery::Pasted { method: InjectMethod::Uinput });
        assert_eq!(a.sent.lock().unwrap().len(), 1);
        assert_eq!(*b.sent.lock().unwrap(), vec![crate::default_chord()]);
        assert!(c.sent.lock().unwrap().is_empty());
        assert_eq!(log(&clip), vec!["set:hi:true", "arm"]);
    }

    #[test]
    fn all_injectors_failing_leaves_text_copied() {
        let clip = Arc::new(FakeClip::default());
        let p = pipeline(clip.clone(), vec![FakeInjector::new(InjectMethod::VirtualKeyboard, false)]);
        let d = p.deliver("hi", None, &vf_core::Output::default()).unwrap();
        assert!(matches!(d, Delivery::Copied { reason } if reason.contains("VirtualKeyboard")));
        assert_eq!(log(&clip), vec!["set:hi:true", "disarm"]);
    }

    #[test]
    fn no_injectors_copies() {
        let clip = Arc::new(FakeClip::default());
        let d = pipeline(clip.clone(), vec![]).deliver("hi", None, &vf_core::Output::default()).unwrap();
        assert_eq!(d, Delivery::Copied { reason: "no paste injector available".into() });
    }

    #[test]
    fn clipboard_only_mode_never_injects() {
        let clip = Arc::new(FakeClip::default());
        let inj = FakeInjector::new(InjectMethod::VirtualKeyboard, true);
        let settings = vf_core::Output { mode: OutputMode::ClipboardOnly, ..Default::default() };
        let d = pipeline(clip.clone(), vec![inj.clone()]).deliver("hi", None, &settings).unwrap();
        assert!(matches!(d, Delivery::Copied { .. }));
        assert!(inj.sent.lock().unwrap().is_empty());
        assert_eq!(log(&clip), vec!["copy:hi"]);
    }

    #[test]
    fn blocked_foreground_copies_without_injecting() {
        let clip = Arc::new(FakeClip::default());
        let inj = FakeInjector::new(InjectMethod::WinSendInput, true);
        let mut p = pipeline(clip.clone(), vec![inj.clone()]);
        p.platform_block = || Some("elevated window".into());
        let d = p.deliver("hi", None, &vf_core::Output::default()).unwrap();
        assert_eq!(d, Delivery::Copied { reason: "elevated window".into() });
        assert!(inj.sent.lock().unwrap().is_empty());
    }

    #[test]
    fn restore_off_and_prepend_space_pass_through() {
        let clip = Arc::new(FakeClip::default());
        let settings = vf_core::Output { restore_clipboard: false, prepend_space: true, ..Default::default() };
        let p = pipeline(clip.clone(), vec![FakeInjector::new(InjectMethod::VirtualKeyboard, true)]);
        p.deliver("hi", None, &settings).unwrap();
        assert_eq!(log(&clip), vec!["set: hi:false", "arm"]);
    }

    #[test]
    fn text_is_passed_verbatim_without_added_newline() {
        let clip = Arc::new(FakeClip::default());
        let p = pipeline(clip.clone(), vec![FakeInjector::new(InjectMethod::VirtualKeyboard, true)]);
        p.deliver("héllo wörld — 東京 ✓", None, &vf_core::Output::default()).unwrap();
        assert_eq!(log(&clip)[0], "set:héllo wörld — 東京 ✓:true");
    }

    #[test]
    fn app_override_chord_reaches_injector() {
        let clip = Arc::new(FakeClip::default());
        let inj = FakeInjector::new(InjectMethod::VirtualKeyboard, true);
        let settings = vf_core::Output {
            per_app: vec![AppOverride {
                app: AppId("code".into()),
                chord: Some(PasteChord::CtrlShiftV),
                cleanup: None,
                style: None,
                prompt: None,
            }],
            ..Default::default()
        };
        let p = pipeline(clip, vec![inj.clone()]);
        p.deliver("x", Some(&AppId("Code".into())), &settings).unwrap();
        assert_eq!(*inj.sent.lock().unwrap(), vec![PasteChord::CtrlShiftV]);
    }

    #[test]
    fn waits_for_the_hand_before_touching_the_clipboard() {
        let clip = Arc::new(FakeClip::default());
        let (c, start) = (clip.clone(), Instant::now());
        let mut p = pipeline(clip.clone(), vec![FakeInjector::new(InjectMethod::VirtualKeyboard, true)]);
        p.probe = Some(Arc::new(move || {
            assert!(log(&c).is_empty(), "clipboard set while a key was down");
            start.elapsed() < Duration::from_millis(60)
        }));
        p.deliver("x", None, &vf_core::Output::default()).unwrap();
        assert!(start.elapsed() >= Duration::from_millis(60));
        assert_eq!(log(&clip), vec!["set:x:true", "arm"]);
    }

    #[test]
    fn a_key_that_never_comes_up_leaves_the_text_copied() {
        let clip = Arc::new(FakeClip::default());
        let inj = FakeInjector::new(InjectMethod::VirtualKeyboard, true);
        let mut p = pipeline(clip.clone(), vec![inj.clone()]);
        p.probe = Some(Arc::new(|| true));
        let d = p.deliver("x", None, &vf_core::Output::default()).unwrap();
        assert!(matches!(d, Delivery::Copied { .. }), "{d:?}");
        assert!(inj.sent.lock().unwrap().is_empty());
        assert_eq!(log(&clip), vec!["copy:x"]);
    }

    struct FakeTyper {
        works: bool,
        typed: Mutex<Vec<String>>,
    }

    impl FakeTyper {
        fn new(works: bool) -> Arc<FakeTyper> {
            Arc::new(FakeTyper { works, typed: Mutex::new(Vec::new()) })
        }
    }

    impl Typer for FakeTyper {
        fn type_text(&self, text: &str) -> Result<InjectMethod> {
            self.typed.lock().unwrap().push(text.to_owned());
            if self.works {
                Ok(InjectMethod::VirtualKeyboard)
            } else {
                Err(anyhow!("compositor lacks virtual keyboard"))
            }
        }
    }

    fn type_mode() -> vf_core::Output {
        vf_core::Output { mode: OutputMode::Type, ..Default::default() }
    }

    #[test]
    fn type_mode_types_without_touching_clipboard() {
        let clip = Arc::new(FakeClip::default());
        let inj = FakeInjector::new(InjectMethod::VirtualKeyboard, true);
        let typer = FakeTyper::new(true);
        let mut p = pipeline(clip.clone(), vec![inj.clone()]);
        p.typer = Some(typer.clone());
        let d = p.deliver("héllo", None, &type_mode()).unwrap();
        assert_eq!(d, Delivery::Typed { method: InjectMethod::VirtualKeyboard });
        assert_eq!(*typer.typed.lock().unwrap(), vec!["héllo"]);
        assert!(log(&clip).is_empty(), "clipboard untouched");
        assert!(inj.sent.lock().unwrap().is_empty());
    }

    #[test]
    fn type_mode_falls_back_to_paste_on_error() {
        let clip = Arc::new(FakeClip::default());
        let inj = FakeInjector::new(InjectMethod::WtypeBin, true);
        let typer = FakeTyper::new(false);
        let mut p = pipeline(clip.clone(), vec![inj.clone()]);
        p.typer = Some(typer.clone());
        let d = p.deliver("hi", None, &type_mode()).unwrap();
        assert_eq!(d, Delivery::Pasted { method: InjectMethod::WtypeBin });
        assert_eq!(typer.typed.lock().unwrap().len(), 1);
        assert_eq!(log(&clip), vec!["set:hi:true", "arm"], "clipboard path ran");
        assert_eq!(inj.sent.lock().unwrap().len(), 1);
    }

    #[test]
    fn type_mode_without_typer_pastes() {
        let clip = Arc::new(FakeClip::default());
        let p = pipeline(clip.clone(), vec![FakeInjector::new(InjectMethod::XTest, true)]);
        let d = p.deliver("hi", None, &type_mode()).unwrap();
        assert_eq!(d, Delivery::Pasted { method: InjectMethod::XTest });
        assert_eq!(log(&clip), vec!["set:hi:true", "arm"]);
    }

    #[test]
    fn type_mode_waits_for_modifiers_before_typing() {
        let held = Arc::new(AtomicBool::new(true));
        let h = held.clone();
        let mut p = pipeline(Arc::new(FakeClip::default()), vec![]);
        p.typer = Some(FakeTyper::new(true));
        p.probe = Some(Arc::new(move || h.load(Ordering::SeqCst)));
        let releaser = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            held.store(false, Ordering::SeqCst);
        });
        let start = Instant::now();
        p.deliver("x", None, &type_mode()).unwrap();
        assert!(start.elapsed() >= Duration::from_millis(55));
        releaser.join().unwrap();
    }

    #[test]
    fn append_space_once() {
        let both = vf_core::Output { prepend_space: true, append_space: true, ..Default::default() };
        assert_eq!(spaced("hi", &both), " hi ");
        assert_eq!(spaced("hi ", &both), " hi ", "already ends in whitespace");
        assert_eq!(spaced(" hi", &both), " hi ", "already starts with whitespace");
        assert_eq!(spaced("hi\n", &both), " hi\n");
        assert_eq!(spaced("", &both), "");
        let append = vf_core::Output { append_space: true, ..Default::default() };
        assert_eq!(spaced("hi", &append), "hi ");
        assert_eq!(spaced("hi", &vf_core::Output::default()), "hi");

        let typer = FakeTyper::new(true);
        let mut p = pipeline(Arc::new(FakeClip::default()), vec![]);
        p.typer = Some(typer.clone());
        let settings = vf_core::Output { mode: OutputMode::Type, ..both.clone() };
        p.deliver("hi", None, &settings).unwrap();
        assert_eq!(*typer.typed.lock().unwrap(), vec![" hi "]);
        let clip = Arc::new(FakeClip::default());
        pipeline(clip.clone(), vec![FakeInjector::new(InjectMethod::VirtualKeyboard, true)])
            .deliver("hi", None, &both)
            .unwrap();
        assert_eq!(log(&clip)[0], "set: hi :true");
    }
}
