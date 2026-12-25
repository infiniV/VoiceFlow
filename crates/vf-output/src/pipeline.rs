use std::sync::Arc;
use std::time::{Duration, Instant};

use vf_core::{Delivery, InjectMethod, OutputMode, PasteChord, Result};

use crate::Window;
use crate::terminal::{is_terminal, parts};

/// Returns true while a hand may still be on the hotkey.
pub type ModifierProbe = Arc<dyn Fn() -> bool + Send + Sync>;

/// Told the chord right before its keys go down, and `None` once they are up again.
pub type KeysNotice = Arc<dyn Fn(Option<PasteChord>) + Send + Sync>;

/// Past this the paste is given up: the text stays on the clipboard rather than mixing with held keys.
pub const HANDS_WAIT: Duration = Duration::from_secs(2);
/// A target that has not read the text by now did not take the paste.
const READ_CAP: Duration = Duration::from_millis(1500);
/// Between two parts of a long text. A terminal drops a paste that comes while it still hands over the last one, and an
/// agent joins pastes that come close together, which would fold them again.
const PART_GAP: Duration = Duration::from_millis(150);
/// The same where nobody says when a part was read: long enough for a target that is not stuck.
const BLIND_GAP: Duration = Duration::from_millis(400);

const KEYS_HELD: &str = "The hotkey was still held down.";
const MOVED: &str = "You had moved to another window.";
const TAKEN: &str = "Another app changed the clipboard at that moment.";
const NOT_READ: &str = "The window did not take it.";
const NO_KEYS: &str = "VoiceFlow could not press the paste keys.";
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only Linux desktops ask for this"))]
pub(crate) const NOT_ALLOWED: &str = "Your desktop has not allowed VoiceFlow to paste yet.";

/// Whether a paste now would give our text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hold {
    /// Yes, and a read of it will be seen.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the Wayland clipboard sees reads"))]
    Ours,
    /// Yes, but its reads are not visible here.
    Blind,
    /// No: another app has copied something.
    Lost,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the Wayland clipboard sees reads"))]
pub(crate) enum Read {
    /// `by`: the window that read it, where the desktop says so.
    Seen {
        by: Option<String>,
    },
    /// Another app took the clipboard first.
    Lost,
    Never,
}

/// What the clipboard holds after a paste.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum After {
    /// What was there before the first [`ClipboardSink::offer`].
    Before,
    Text(String),
}

pub(crate) trait ClipboardSink: Send + Sync {
    /// Puts `text` on the clipboard for a paste, marked sensitive. The first call since the last `finish` or `copy`
    /// remembers what was there.
    fn offer(&self, text: &str) -> Result<()>;
    /// Gives clipboard managers a moment to read the text, then says who holds the clipboard.
    fn confirm(&self) -> Hold;
    /// Waits for the first read after `since`.
    fn wait_read(&self, since: Instant, cap: Duration) -> Read;
    /// The paste is done. Once the target has stopped reading, `after` goes on the clipboard, unless another app has
    /// copied something meanwhile.
    fn finish(&self, after: After);
    /// Puts `text` on the clipboard to stay, and forgets what was there.
    fn copy(&self, text: &str) -> Result<()>;
}

/// An error of an [`Injector`] in words for the user. Any other error is for the log.
#[derive(Debug)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only Linux has injectors that say why"))]
pub(crate) struct Said(pub &'static str);

impl std::fmt::Display for Said {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Said {}

pub(crate) trait Injector: Send + Sync {
    fn method(&self) -> InjectMethod;
    /// Does whatever takes time before the first key, and presses none. The hands and the window are checked after it.
    fn get_ready(&self) -> Result<()> {
        Ok(())
    }
    /// Whether the desktop lets it press keys. Only a method the user has to agree to can say no.
    fn allowed(&self) -> bool {
        true
    }
    /// Whether it can tell where the keys are on the user's layouts.
    fn knows_the_keys(&self) -> bool {
        true
    }
    /// Asks the user, and waits for the answer.
    fn ask(&self) -> Result<bool> {
        Ok(true)
    }
    /// Ends what the user agreed to. An answer still on its way counts for nothing, and is not kept.
    fn forget(&self) {}
    /// Sends `chord` (never `Auto`) to the focused window. Only the chord's keys, never Enter.
    fn paste(&self, chord: PasteChord) -> Result<()>;
}

pub(crate) trait Desktop: Send + Sync {
    /// The window that has the focus; `None` when none has, or the desktop does not say.
    fn focused(&self) -> Option<Window>;
    /// Whether [`Desktop::paste_into`] works here.
    fn reaches_any_window(&self) -> bool {
        false
    }
    /// Sends `chord` to `window`, focused or not. An error means that no key was sent.
    fn paste_into(&self, _window: &Window, _chord: PasteChord) -> Result<InjectMethod> {
        anyhow::bail!("this desktop sends keys to the focused window only")
    }
    /// Why the focused window cannot get keys from us, if so.
    fn blocked(&self) -> Option<String> {
        None
    }
}

#[derive(Clone)]
pub(crate) struct Pipeline {
    pub clipboard: Arc<dyn ClipboardSink>,
    pub desktop: Arc<dyn Desktop>,
    pub injectors: Vec<Arc<dyn Injector>>,
    pub probe: Option<ModifierProbe>,
    pub notice: Option<KeysNotice>,
}

/// While it lives the paste keys may be down. A panic ends it too.
struct Pressing<'a>(Option<&'a KeysNotice>);

impl<'a> Pressing<'a> {
    fn new(notice: Option<&'a KeysNotice>, chord: PasteChord) -> Pressing<'a> {
        if let Some(tell) = notice {
            tell(Some(chord));
        }
        Pressing(notice)
    }
}

impl Drop for Pressing<'_> {
    fn drop(&mut self) {
        if let Some(tell) = self.0 {
            tell(None);
        }
    }
}

/// The error is what the user reads.
type Attempt<T> = std::result::Result<T, String>;

/// How one paste went.
struct Sent {
    method: InjectMethod,
    /// The target itself read the text.
    by_target: bool,
    blind: bool,
}

impl Pipeline {
    /// Pastes `text` into `target`, the window the user spoke to, or leaves it on the clipboard and says why.
    pub fn deliver(&self, text: &str, target: Option<&Window>, settings: &vf_core::Output) -> Result<Delivery> {
        let text = spaced(text, settings);
        if settings.mode == OutputMode::ClipboardOnly {
            self.clipboard.copy(&text)?;
            return Ok(Delivery::Copied { reason: "clipboard-only mode".into() });
        }
        let app = target.and_then(|t| t.app.as_ref());
        let chord = crate::resolve_chord(settings, app);
        let parts = if app.is_some_and(is_terminal) { parts(&text) } else { vec![text.as_str()] };
        // Nothing says which program has the text, or what it does with Ctrl V: a hand may have to paste it.
        let unnamed = app.is_none();
        let mut last: Option<Sent> = None;
        let (mut done, mut by_target) = (0, true);
        for part in parts {
            if let Some(last) = &last {
                std::thread::sleep(if last.blind { BLIND_GAP } else { PART_GAP });
            }
            match self.paste(part, target, chord) {
                Ok(sent) => {
                    by_target &= sent.by_target;
                    last = Some(sent);
                }
                Err(why) => return self.leave(&text[done..], done > 0, &why, target, settings),
            }
            done += part.len();
        }
        let Some(Sent { method, blind, .. }) = last else { anyhow::bail!("nothing to paste") };
        let restore = settings.restore_clipboard && !(blind && unnamed);
        self.clipboard.finish(if restore { After::Before } else { After::Text(text) });
        Ok(if by_target { Delivery::Pasted { method } } else { Delivery::Sent { method } })
    }

    pub fn keys_held(&self, text: &str, target: Option<&Window>, settings: &vf_core::Output) -> Result<Delivery> {
        self.leave(&spaced(text, settings), false, KEYS_HELD, target, settings)
    }

    /// Leaves `text` on the clipboard for a paste by hand. `rest`: what came before it is in the target already.
    fn leave(
        &self,
        text: &str,
        rest: bool,
        why: &str,
        target: Option<&Window>,
        settings: &vf_core::Output,
    ) -> Result<Delivery> {
        self.clipboard.copy(text)?;
        // The rest belongs behind the first parts. Anything else can go where the user is now.
        let here = if rest { None } else { self.desktop.focused() };
        let app = here.as_ref().or(target).and_then(|w| w.app.as_ref());
        Ok(Delivery::NotPasted { reason: why.into(), press: crate::resolve_chord(settings, app), rest })
    }

    /// One paste. An error says why the text is not in the target.
    fn paste(&self, text: &str, target: Option<&Window>, chord: PasteChord) -> Attempt<Sent> {
        self.get_ready()?;
        // Before the clipboard is touched: whatever the user copies while we wait must not be pasted, or lost.
        self.hands_off()?;
        self.check_target(target)?;
        if let Some(why) = self.desktop.blocked() {
            return Err(why);
        }
        self.clipboard.offer(text).map_err(|e| {
            log::warn!("setting the clipboard for a paste: {e:#}");
            "The clipboard could not be set.".to_string()
        })?;
        let mut hold = self.clipboard.confirm();
        // Saving a large clipboard takes time, and the user may be talking again.
        if self.on_keys() {
            self.hands_off()?;
            hold = self.clipboard.confirm();
        }
        if hold == Hold::Lost {
            return Err(TAKEN.into());
        }
        self.check_target(target)?;
        let sent_at = Instant::now();
        let method = self.press(target, chord)?;
        let unknown = Sent { method, by_target: false, blind: true };
        if hold == Hold::Blind {
            return Ok(unknown);
        }
        match self.clipboard.wait_read(sent_at, READ_CAP) {
            Read::Seen { by } => {
                Ok(Sent { by_target: by.is_some() && by.as_ref() == target.map(|t| &t.id), blind: false, ..unknown })
            }
            // Some clipboard managers take every copy over with the same contents.
            Read::Lost if self.clipboard.confirm() != Hold::Lost => Ok(unknown),
            Read::Lost => Err(TAKEN.into()),
            Read::Never => Err(NOT_READ.into()),
        }
    }

    fn press(&self, target: Option<&Window>, chord: PasteChord) -> Attempt<InjectMethod> {
        let _pressing = Pressing::new(self.notice.as_ref(), chord);
        if let Some(target) = target.filter(|_| self.desktop.reaches_any_window()) {
            match self.desktop.paste_into(target, chord) {
                Ok(method) => return Ok(method),
                Err(e) => log::warn!("sending the paste keys to one window: {e:#}"),
            }
            if !self.has_focus(target) {
                return Err(MOVED.into());
            }
        }
        let mut why = NO_KEYS;
        for injector in &self.injectors {
            match injector.paste(chord) {
                Ok(()) => return Ok(injector.method()),
                Err(e) => why = refused(injector.as_ref(), &e, why),
            }
        }
        Err(why.into())
    }

    /// Waits until one way to press keys is ready.
    pub fn get_ready(&self) -> Attempt<()> {
        if self.desktop.reaches_any_window() {
            return Ok(());
        }
        let mut why = NO_KEYS;
        for injector in &self.injectors {
            match injector.get_ready() {
                Ok(()) => return Ok(()),
                Err(e) => why = refused(injector.as_ref(), &e, why),
            }
        }
        Err(why.into())
    }

    fn check_target(&self, target: Option<&Window>) -> Attempt<()> {
        let ok = target.is_none_or(|t| self.desktop.reaches_any_window() || self.has_focus(t));
        if ok { Ok(()) } else { Err(MOVED.into()) }
    }

    fn has_focus(&self, window: &Window) -> bool {
        self.desktop.focused().is_some_and(|w| w.id == window.id)
    }

    fn on_keys(&self) -> bool {
        self.probe.as_ref().is_some_and(|on_keys| on_keys())
    }

    /// Waits until no hand is on the hotkey.
    fn hands_off(&self) -> Attempt<()> {
        let start = Instant::now();
        while self.on_keys() {
            if start.elapsed() >= HANDS_WAIT {
                return Err(KEYS_HELD.into());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    }
}

/// Logs why `injector` pressed nothing. Returns what the user is told: the first reason meant for them.
fn refused(injector: &dyn Injector, e: &anyhow::Error, so_far: &'static str) -> &'static str {
    log::warn!("paste via {:?} failed: {e:#}", injector.method());
    match e.downcast_ref::<Said>() {
        Some(said) if so_far == NO_KEYS => said.0,
        _ => so_far,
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
    use crate::desk::{Content, Desk, MAIN};
    use std::sync::atomic::{AtomicBool, Ordering};
    use vf_core::{AppId, AppOverride};

    const SINK: InjectMethod = InjectMethod::FileSink;

    fn window(id: &str, app: &str) -> Window {
        Window { id: id.into(), app: Some(AppId(app.into())), pid: None }
    }

    /// A desktop with an editor in front and something on the clipboard.
    fn desk() -> Arc<Desk> {
        let d = Desk::default();
        d.with(|s| {
            s.focus = Some(window(MAIN, "editor"));
            s.clipboard = Some(Content::Text("before".into()));
        });
        Arc::new(d)
    }

    fn pipeline(desk: &Arc<Desk>) -> Pipeline {
        Pipeline {
            clipboard: desk.clone(),
            desktop: desk.clone(),
            injectors: vec![desk.clone()],
            probe: None,
            notice: None,
        }
    }

    /// Delivers to the window that has the focus now.
    fn send(desk: &Arc<Desk>, text: &str) -> Delivery {
        send_with(&pipeline(desk), desk, text, &vf_core::Output::default())
    }

    fn send_with(p: &Pipeline, desk: &Arc<Desk>, text: &str, settings: &vf_core::Output) -> Delivery {
        p.deliver(text, desk.focused().as_ref(), settings).unwrap()
    }

    fn text(s: &str) -> Option<Content> {
        Some(Content::Text(s.into()))
    }

    /// The text is on the clipboard to stay, and no window got it.
    #[track_caller]
    fn not_landed(desk: &Desk, d: &Delivery, why: &str, want: &str) {
        assert!(matches!(d, Delivery::NotPasted { reason, rest: false, .. } if reason == why), "{d:?}");
        assert_eq!(desk.clipboard(), text(want));
        assert_eq!(desk.got(MAIN), "");
    }

    // The outcome table of docs/v2/redo/answers/dictation-loop.md, Q3.

    #[test]
    fn landed_when_the_target_itself_read_it() {
        let d = desk();
        d.with(|s| s.names_readers = true);
        assert_eq!(send(&d, "hello"), Delivery::Pasted { method: SINK });
        assert_eq!((d.got(MAIN).as_str(), d.clipboard()), ("hello", text("before")));
    }

    #[test]
    fn sent_when_somebody_read_it() {
        let d = desk();
        assert_eq!(send(&d, "hello"), Delivery::Sent { method: SINK });
        assert_eq!((d.got(MAIN).as_str(), d.clipboard()), ("hello", text("before")));
    }

    #[test]
    fn sent_when_the_desktop_cannot_see_reads() {
        let d = desk();
        d.with(|s| s.blind = true);
        assert_eq!(send(&d, "hello"), Delivery::Sent { method: SINK });
        assert_eq!((d.got(MAIN).as_str(), d.clipboard()), ("hello", text("before")));
    }

    #[test]
    fn a_window_nobody_can_name_leaves_the_text_on_the_clipboard_too() {
        let d = desk();
        d.with(|s| (s.blind, s.focus) = (true, Some(Window { id: MAIN.into(), app: None, pid: None })));
        let p = pipeline(&d);
        assert_eq!(p.deliver("hello", None, &Default::default()).unwrap(), Delivery::Sent { method: SINK });
        assert_eq!((d.got(MAIN).as_str(), d.clipboard()), ("hello", text("hello")));
    }

    #[test]
    fn not_landed_when_the_keys_cannot_be_sent() {
        let d = desk();
        let p = Pipeline { injectors: vec![], ..pipeline(&d) };
        let r = send_with(&p, &d, "hello", &vf_core::Output::default());
        not_landed(&d, &r, NO_KEYS, "hello");
    }

    #[test]
    fn not_landed_in_a_window_that_takes_no_keys_from_us() {
        let d = desk();
        d.with(|s| s.blocked = Some("It runs as administrator.".into()));
        let r = send(&d, "hello");
        not_landed(&d, &r, "It runs as administrator.", "hello");
    }

    // The disturbance table, same place.

    #[test]
    fn a_frozen_target_is_not_landed_and_finds_the_text_when_it_wakes() {
        let d = desk();
        d.with(|s| s.late = Some(Duration::from_millis(1800)));
        let t = Instant::now();
        let r = send(&d, "hello");
        assert!(t.elapsed() >= READ_CAP);
        not_landed(&d, &r, NOT_READ, "hello");
        d.wake();
        assert_eq!(d.got(MAIN), "hello");
    }

    #[test]
    fn a_target_that_is_only_slow_still_gets_it() {
        let d = desk();
        d.with(|s| s.late = Some(Duration::from_millis(500)));
        assert_eq!(send(&d, "hello"), Delivery::Sent { method: SINK });
        assert_eq!(d.got(MAIN), "hello");
    }

    #[test]
    fn a_clipboard_manager_that_reads_first_does_not_count() {
        let d = desk();
        d.with(|s| (s.manager, s.late) = (true, Some(Duration::from_millis(1800))));
        let r = send(&d, "hello");
        not_landed(&d, &r, NOT_READ, "hello");
    }

    #[test]
    fn a_manager_that_takes_the_clipboard_over_with_the_same_text_is_no_reason_to_stop() {
        let d = desk();
        d.with(|s| s.on_settle = Some(Box::new(|s| (s.ours, s.blind) = (false, true))));
        assert_eq!(send(&d, "hello"), Delivery::Sent { method: SINK });
        assert_eq!(d.got(MAIN), "hello");
    }

    /// The key comes up after 60 ms; `meanwhile` happens at 30.
    fn with_held_key(d: &Arc<Desk>, meanwhile: impl Fn(&Desk) + Send + Sync + 'static) -> Pipeline {
        let (start, desk, did) = (Instant::now(), d.clone(), AtomicBool::new(false));
        let probe = move || {
            assert_ne!(desk.clipboard(), text("hello"), "clipboard set while a key was down");
            if start.elapsed() > Duration::from_millis(30) && !did.swap(true, Ordering::Relaxed) {
                meanwhile(&desk);
            }
            start.elapsed() < Duration::from_millis(60)
        };
        // Only the first wait: later calls would see our text on the clipboard.
        let over = AtomicBool::new(false);
        let probe = move || {
            if over.load(Ordering::Relaxed) {
                return false;
            }
            let on = probe();
            over.store(!on, Ordering::Relaxed);
            on
        };
        Pipeline { probe: Some(Arc::new(probe)), ..pipeline(d) }
    }

    #[test]
    fn another_app_copies_during_the_wait_and_both_texts_survive() {
        let d = desk();
        let p = with_held_key(&d, |d| d.with(|s| s.other_app_copies("newer")));
        assert_eq!(send_with(&p, &d, "hello", &vf_core::Output::default()), Delivery::Sent { method: SINK });
        assert_eq!((d.got(MAIN).as_str(), d.clipboard()), ("hello", text("newer")));
    }

    #[test]
    fn another_app_copies_just_before_the_keys() {
        let d = desk();
        d.with(|s| s.on_settle = Some(Box::new(|s| s.other_app_copies("newer"))));
        let r = send(&d, "hello");
        not_landed(&d, &r, TAKEN, "hello");
    }

    #[test]
    fn another_app_copies_before_the_target_reads() {
        let d = desk();
        d.with(|s| s.on_keys = Some(Box::new(|s| s.other_app_copies("newer"))));
        let r = send(&d, "hello");
        assert!(matches!(&r, Delivery::NotPasted { reason, .. } if reason == TAKEN), "{r:?}");
        assert_eq!(d.clipboard(), text("hello"));
    }

    #[test]
    fn focus_moves_during_the_wait_and_the_other_window_gets_nothing() {
        let d = desk();
        let p = with_held_key(&d, |d| d.with(|s| s.focus = Some(window("b", "foot"))));
        let r = send_with(&p, &d, "hello", &vf_core::Output::default());
        not_landed(&d, &r, MOVED, "hello");
        assert_eq!(d.got("b"), "");
        // The card is read in the terminal the user is in now.
        assert!(matches!(r, Delivery::NotPasted { press: PasteChord::CtrlShiftV, .. }) || cfg!(target_os = "macos"));
    }

    #[test]
    fn focus_moves_just_before_the_keys() {
        let d = desk();
        d.with(|s| s.on_settle = Some(Box::new(|s| s.focus = Some(window("b", "editor")))));
        let r = send(&d, "hello");
        not_landed(&d, &r, MOVED, "hello");
        assert_eq!(d.got("b"), "");
    }

    #[test]
    fn no_window_has_the_focus_any_more() {
        let d = desk();
        let was = d.focused();
        d.with(|s| s.focus = None);
        let r = pipeline(&d).deliver("hello", was.as_ref(), &vf_core::Output::default()).unwrap();
        not_landed(&d, &r, MOVED, "hello");
    }

    #[test]
    fn where_keys_reach_any_window_the_old_one_gets_the_text() {
        let d = desk();
        d.with(|s| s.addressed = true);
        let p = with_held_key(&d, |d| d.with(|s| s.focus = Some(window("b", "editor"))));
        let r = send_with(&p, &d, "hello", &vf_core::Output::default());
        assert_eq!(r, Delivery::Sent { method: InjectMethod::HyprlandShortcut });
        assert_eq!((d.got(MAIN).as_str(), d.got("b").as_str()), ("hello", ""));
    }

    #[test]
    fn a_window_that_was_closed_is_not_replaced_by_the_one_in_front() {
        let d = desk();
        let was = d.focused();
        d.with(|s| (s.addressed, s.closed, s.focus) = (true, Some(MAIN.into()), Some(window("b", "editor"))));
        let r = pipeline(&d).deliver("hello", was.as_ref(), &vf_core::Output::default()).unwrap();
        not_landed(&d, &r, MOVED, "hello");
        assert_eq!(d.got("b"), "");
    }

    #[test]
    fn keys_still_held_leave_the_text_copied() {
        let d = desk();
        let p = Pipeline { probe: Some(Arc::new(|| true)), ..pipeline(&d) };
        let r = send_with(&p, &d, "hello", &vf_core::Output::default());
        not_landed(&d, &r, KEYS_HELD, "hello");
    }

    #[test]
    fn an_image_on_the_clipboard_comes_back() {
        let d = desk();
        let image = Some(Content::Image(vec![137, 80, 78, 71]));
        d.with(|s| s.clipboard = image.clone());
        send(&d, "hello");
        assert_eq!((d.got(MAIN).as_str(), d.clipboard()), ("hello", image));
    }

    // Long texts.

    fn long() -> String {
        let text: String =
            "Prüfe den Bug 🐛, naïve café, 東京 👩‍👩‍👧 und e\u{301}cole. ".chars().cycle().take(2000).collect();
        assert_eq!(text.chars().count(), 2000);
        text
    }

    #[test]
    fn a_long_text_reaches_a_terminal_in_parts_byte_for_byte() {
        for (known, blind) in [(true, false), (false, false), (false, true)] {
            let d = desk();
            d.with(|s| {
                s.focus = Some(window(MAIN, "foot"));
                (s.names_readers, s.blind) = (known, blind);
            });
            let r = send(&d, &long());
            assert_eq!(matches!(r, Delivery::Pasted { .. }), known, "{r:?}");
            assert_eq!(d.got(MAIN), long());
            let sizes: Vec<usize> = d.with(|s| s.pastes.iter().map(|p| p.text.chars().count()).collect());
            assert!(sizes.len() >= 3 && sizes.iter().all(|n| *n <= 700), "{sizes:?}");
            assert_eq!(d.clipboard(), text("before"));
        }
    }

    #[test]
    fn a_long_text_goes_into_an_editor_at_once() {
        let d = desk();
        send(&d, &long());
        assert_eq!(d.with(|s| s.pastes.len()), 1);
    }

    #[test]
    fn a_long_text_stops_when_focus_moves_and_the_rest_is_on_the_clipboard() {
        let d = desk();
        d.with(|s| {
            s.focus = Some(window(MAIN, "foot"));
            s.move_after = Some((1, window("b", "editor")));
        });
        let r = send(&d, &long());
        assert!(matches!(&r, Delivery::NotPasted { reason, rest: true, .. } if reason == MOVED), "{r:?}");
        // The rest goes back into the terminal, so the card names the terminal's key.
        assert!(matches!(r, Delivery::NotPasted { press: PasteChord::CtrlShiftV, .. }) || cfg!(target_os = "macos"));
        let first = d.got(MAIN);
        assert!(!first.is_empty() && d.got("b").is_empty());
        let Some(Content::Text(rest)) = d.clipboard() else { panic!("no text on the clipboard") };
        assert_eq!(first + &rest, long());
    }

    #[test]
    fn a_long_text_stops_when_the_terminal_hangs_halfway() {
        let d = desk();
        d.with(|s| {
            s.focus = Some(window(MAIN, "foot"));
            s.on_keys = Some(Box::new(|s| {
                if s.pastes.len() == 1 {
                    s.late = Some(Duration::from_secs(60));
                }
            }));
        });
        let r = send(&d, &long());
        assert!(matches!(&r, Delivery::NotPasted { reason, rest: true, .. } if reason == NOT_READ), "{r:?}");
        let Some(Content::Text(rest)) = d.clipboard() else { panic!("no text on the clipboard") };
        assert_eq!(d.got(MAIN) + &rest, long());
    }

    // Settings.

    #[test]
    fn clipboard_only_never_sends_a_key() {
        let d = desk();
        let s = vf_core::Output { mode: OutputMode::ClipboardOnly, ..Default::default() };
        let r = send_with(&pipeline(&d), &d, "hello", &s);
        assert!(matches!(r, Delivery::Copied { .. }), "{r:?}");
        assert_eq!((d.got(MAIN).as_str(), d.clipboard()), ("", text("hello")));
    }

    #[test]
    fn restore_off_leaves_the_whole_text_on_the_clipboard() {
        let d = desk();
        d.with(|s| s.focus = Some(window(MAIN, "foot")));
        let s = vf_core::Output { restore_clipboard: false, ..Default::default() };
        send_with(&pipeline(&d), &d, &long(), &s);
        assert_eq!((d.got(MAIN), d.clipboard()), (long(), text(&long())));
    }

    #[test]
    fn a_stored_key_wins_and_a_per_app_key_wins_over_it() {
        let over = |app: &str| AppOverride {
            app: AppId(app.into()),
            chord: Some(PasteChord::ShiftInsert),
            cleanup: None,
            style: None,
        };
        let s = vf_core::Output { chord: PasteChord::CtrlV, per_app: vec![over("Kitty")], ..Default::default() };
        for (app, want) in [("foot", PasteChord::CtrlV), ("kitty", PasteChord::ShiftInsert)] {
            let d = desk();
            d.with(|s| s.focus = Some(window(MAIN, app)));
            send_with(&pipeline(&d), &d, "x", &s);
            assert_eq!(d.with(|s| s.pastes[0].chord), want);
        }
    }

    #[test]
    fn the_first_way_to_send_keys_that_works_is_used() {
        struct Broken;
        impl Injector for Broken {
            fn method(&self) -> InjectMethod {
                InjectMethod::VirtualKeyboard
            }
            fn paste(&self, _: PasteChord) -> Result<()> {
                anyhow::bail!("unavailable")
            }
        }
        let d = desk();
        let p = Pipeline { injectors: vec![Arc::new(Broken), d.clone()], ..pipeline(&d) };
        let r = send_with(&p, &d, "héllo wörld, 東京 ✓", &vf_core::Output::default());
        assert_eq!(r, Delivery::Sent { method: SINK });
        assert_eq!(d.got(MAIN), "héllo wörld, 東京 ✓");
    }

    /// Notes what it is asked, and says `why` instead of pressing keys.
    struct Refuses(Said, std::sync::Mutex<Vec<&'static str>>);

    impl Injector for Refuses {
        fn method(&self) -> InjectMethod {
            InjectMethod::Uinput
        }
        fn get_ready(&self) -> Result<()> {
            self.1.lock().unwrap().push("ready");
            Err(Said(self.0.0).into())
        }
        fn paste(&self, _: PasteChord) -> Result<()> {
            self.1.lock().unwrap().push("paste");
            Err(Said(self.0.0).into())
        }
    }

    #[test]
    fn a_way_that_cannot_get_ready_says_why_and_the_text_is_copied() {
        let d = desk();
        let refuses = Arc::new(Refuses(Said("Which layout is on?"), Default::default()));
        let p = Pipeline { injectors: vec![refuses.clone()], ..pipeline(&d) };
        let r = send_with(&p, &d, "hello", &vf_core::Output::default());
        not_landed(&d, &r, "Which layout is on?", "hello");
        assert_eq!(*refuses.1.lock().unwrap(), ["ready"], "no key without being ready");
        // The next one in line still gets its turn.
        let p = Pipeline { injectors: vec![refuses, d.clone()], ..pipeline(&d) };
        assert_eq!(send_with(&p, &d, "hello", &vf_core::Output::default()), Delivery::Sent { method: SINK });
    }

    /// Getting ready can take as long as the desktop needs. The user may put a hand back on the key meanwhile.
    #[test]
    fn keys_pressed_while_a_way_gets_ready_are_waited_for() {
        struct Slow(Arc<Desk>, Arc<AtomicBool>);
        impl Injector for Slow {
            fn method(&self) -> InjectMethod {
                SINK
            }
            fn get_ready(&self) -> Result<()> {
                self.1.store(true, Ordering::Relaxed);
                Ok(())
            }
            fn paste(&self, chord: PasteChord) -> Result<()> {
                assert!(!self.1.load(Ordering::Relaxed), "a hand is on the keys");
                Injector::paste(&*self.0, chord)
            }
        }
        let (d, down) = (desk(), Arc::new(AtomicBool::new(false)));
        let probe = {
            let (down, polls) = (down.clone(), std::sync::atomic::AtomicU32::new(0));
            move || {
                if polls.fetch_add(1, Ordering::Relaxed) == 5 {
                    down.store(false, Ordering::Relaxed);
                }
                down.load(Ordering::Relaxed)
            }
        };
        let p =
            Pipeline { injectors: vec![Arc::new(Slow(d.clone(), down))], probe: Some(Arc::new(probe)), ..pipeline(&d) };
        assert_eq!(send_with(&p, &d, "hello", &vf_core::Output::default()), Delivery::Sent { method: SINK });
    }

    #[test]
    fn spaces_are_added_once() {
        let both = vf_core::Output { prepend_space: true, append_space: true, ..Default::default() };
        assert_eq!(spaced("hi", &both), " hi ");
        assert_eq!(spaced("hi ", &both), " hi ", "already ends in whitespace");
        assert_eq!(spaced(" hi", &both), " hi ", "already starts with whitespace");
        assert_eq!(spaced("hi\n", &both), " hi\n");
        assert_eq!(spaced("", &both), "");
        let append = vf_core::Output { append_space: true, ..Default::default() };
        assert_eq!(spaced("hi", &append), "hi ");
        assert_eq!(spaced("hi", &vf_core::Output::default()), "hi");
    }

    /// The hotkey listener must know which keys are the app's own, also after a paste that broke.
    #[test]
    fn the_app_is_told_when_its_own_keys_are_down() {
        struct Presses(Arc<std::sync::Mutex<Vec<String>>>, bool);
        impl Injector for Presses {
            fn method(&self) -> InjectMethod {
                SINK
            }
            fn paste(&self, chord: PasteChord) -> Result<()> {
                self.0.lock().unwrap().push(format!("press {chord:?}"));
                assert!(!self.1, "broken");
                Ok(())
            }
        }
        for breaks in [false, true] {
            let (d, seen) = (desk(), Arc::new(std::sync::Mutex::new(Vec::new())));
            let note = seen.clone();
            let p = Pipeline {
                injectors: vec![Arc::new(Presses(seen.clone(), breaks))],
                notice: Some(Arc::new(move |c| note.lock().unwrap().push(format!("{c:?}")))),
                ..pipeline(&d)
            };
            let press = std::panic::AssertUnwindSafe(|| p.press(None, PasteChord::CtrlV));
            assert_eq!(std::panic::catch_unwind(press).is_err(), breaks);
            assert_eq!(*seen.lock().unwrap(), ["Some(CtrlV)", "press CtrlV", "None"]);
        }
    }
}
