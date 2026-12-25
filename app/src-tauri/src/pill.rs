//! What the pill shows. This is the one place that decides it: the overlay page draws the last `PillEvent` and has no
//! timers for an outcome. It asks `pill_state` when it loads, so a page that starts in the middle of a take is right.

use crate::core::{Core, lock};
use crate::events::{PillEvent, WordsEvent};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri_specta::Event;
use vf_core::{
    AppId, Chord, Delivery, DictationRecord, Empty, Hotkeys, Kept, Mode, Outcome, Output, PasteChord, Phase, SessionId,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub enum Pill {
    Hidden,
    /// `latched`: a tap started it, so pressing `finish` ends it. `quiet`: no voice for a minute.
    Recording {
        elapsed_ms: u64,
        latched: bool,
        quiet: bool,
        finish: Chord,
    },
    Writing,
    Sent,
    /// The text is on the clipboard. `failed`: it should have been pasted.
    Copied {
        press: PasteChord,
        failed: bool,
    },
    /// The first parts of a long text were pasted, and the rest is on the clipboard.
    Rest {
        press: PasteChord,
    },
    /// `voice`: the model found no words in it. Otherwise the model itself failed. `retry`: the key that tries again.
    NoText {
        voice: bool,
        kept: bool,
        retry: Option<Chord>,
    },
    /// The take ended by itself, so its text went to history only.
    Kept {
        why: Kept,
    },
    Silent {
        mic: Option<String>,
    },
    NothingHeard,
    NoMic,
    /// The system's microphone is a headset's, and this one is used instead.
    OtherMic {
        using: String,
    },
}

const QUIET_AFTER: Duration = Duration::from_secs(60);

/// The take that owns the microphone.
struct Clock {
    s: SessionId,
    started: Instant,
    /// It began as a hold, so turning into a toggle means it was tapped.
    held: bool,
    latched: bool,
    finish: Option<Chord>,
    voice_at: Instant,
    quiet: bool,
}

enum Doing {
    Nothing,
    Recording(Clock),
    Writing,
}

struct State {
    doing: Doing,
    /// How the last take ended, until its time is up. It waits while another take records.
    card: Option<Pill>,
    /// Counts what was shown, so a card's timer cannot take away what came after it.
    change: u64,
}

static STATE: Mutex<State> = Mutex::new(State { doing: Doing::Nothing, card: None, change: 0 });

impl State {
    /// What is on screen, with the clock of a running take at `now`.
    fn pill(&self, now: Instant) -> Pill {
        match (&self.doing, &self.card) {
            (Doing::Recording(c), _) => Pill::Recording {
                elapsed_ms: now.duration_since(c.started).as_millis() as u64,
                latched: c.latched,
                quiet: c.quiet,
                finish: c.finish.clone().unwrap_or(Chord(Vec::new())),
            },
            (_, Some(card)) => card.clone(),
            (Doing::Writing, None) => Pill::Writing,
            (Doing::Nothing, None) => Pill::Hidden,
        }
    }

    fn phase(&mut self, phase: &Phase, keys: &Hotkeys, now: Instant) {
        match phase {
            Phase::Recording { s, mode, .. } => self.record(*s, *mode, keys, now),
            // Nothing is heard yet, so nothing may look as if it were.
            Phase::Starting { .. } => (self.doing, self.card) = (Doing::Nothing, None),
            Phase::Transcribing { .. } | Phase::Cleaning { .. } | Phase::Delivering { .. } => {
                self.doing = Doing::Writing;
            }
            Phase::Idle => self.doing = Doing::Nothing,
        }
    }

    fn record(&mut self, s: SessionId, mode: Mode, keys: &Hotkeys, now: Instant) {
        if !matches!(&self.doing, Doing::Recording(c) if c.s == s) {
            self.card = None;
            self.doing = Doing::Recording(Clock {
                s,
                started: now,
                held: mode == Mode::Hold,
                latched: false,
                finish: None,
                voice_at: now,
                quiet: false,
            });
        }
        let Doing::Recording(c) = &mut self.doing else { return };
        // A take that starts as a toggle without our toggle key came from a compositor's bind. That may end on release,
        // so the pill does not say which key ends it.
        c.finish = if c.held { keys.hold.clone().or(keys.language_hold.clone()) } else { keys.toggle.clone() };
        c.latched = mode == Mode::Toggle && c.finish.is_some();
    }

    fn heard(&mut self, s: SessionId, voice: bool, now: Instant) {
        if let Doing::Recording(c) = &mut self.doing
            && c.s == s
        {
            if voice {
                c.voice_at = now;
            }
            c.quiet = now.duration_since(c.voice_at) >= QUIET_AFTER;
        }
    }

    fn listens_to(&self, s: SessionId) -> bool {
        matches!(&self.doing, Doing::Recording(c) if c.s == s)
    }

    /// `None`: this ending has nothing to show.
    fn end(&mut self, s: SessionId, card: Option<Pill>) {
        let another = matches!(&self.doing, Doing::Recording(c) if c.s != s);
        // After the next take a tick or "Nothing heard" would seem to be about that one. Lost text is still worth saying.
        if !another || matches!(card, Some(Pill::Copied { .. } | Pill::Rest { .. } | Pill::NoText { .. })) {
            self.card = card;
        }
    }

    fn expire(&mut self, change: u64) {
        if self.change == change {
            self.card = None;
        }
    }
}

/// How long an outcome stays.
fn lasts(pill: &Pill) -> Option<Duration> {
    Some(Duration::from_millis(match pill {
        Pill::Hidden | Pill::Recording { .. } | Pill::Writing => return None,
        Pill::Sent => 900,
        Pill::NothingHeard => 2_000,
        Pill::Silent { .. } | Pill::NoMic => 6_000,
        Pill::Copied { .. } | Pill::Rest { .. } | Pill::NoText { .. } | Pill::Kept { .. } | Pill::OtherMic { .. } => {
            8_000
        }
    }))
}

/// The card for a text that the user has to paste by hand; `None` if it was pasted. `app` is the window in front.
fn on_clipboard(delivery: &Delivery, out: &Output, app: Option<&AppId>) -> Option<Pill> {
    Some(match delivery {
        Delivery::Pasted { .. } | Delivery::Sent { .. } => return None,
        Delivery::Copied { .. } => Pill::Copied { press: vf_output::resolve_chord(out, app), failed: false },
        Delivery::NotPasted { press, rest: true, .. } => Pill::Rest { press: *press },
        Delivery::NotPasted { press, rest: false, .. } => Pill::Copied { press: *press, failed: true },
    })
}

/// How far a take that failed got.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reached {
    /// The microphone did not open.
    NoMic,
    /// Nothing was saved.
    NoAudio,
    Audio,
}

fn card(
    outcome: &Outcome,
    delivery: &Delivery,
    app: Option<&AppId>,
    out: &Output,
    reached: Reached,
    fix: Option<Chord>,
    mic: impl FnOnce() -> Option<String>,
) -> Option<Pill> {
    // The fix key opens the Dictation page on a take like this with Try again ready (`wantsRetry` in takes.ts).
    let no_text = |voice, kept| Pill::NoText { voice, kept, retry: fix.filter(|_| kept) };
    Some(match outcome {
        Outcome::Delivered => match delivery {
            Delivery::Pasted { .. } | Delivery::Sent { .. } => Pill::Sent,
            _ => on_clipboard(delivery, out, app)?,
        },
        Outcome::Kept { why } => Pill::Kept { why: *why },
        Outcome::Empty { why: Empty::DeadMic } => Pill::Silent { mic: mic() },
        Outcome::Empty { why: Empty::MissedSpeech } => no_text(true, true),
        Outcome::Empty { why: Empty::NoSpeech } | Outcome::TooShort => Pill::NothingHeard,
        Outcome::Failed { .. } => match reached {
            Reached::NoMic => Pill::NoMic,
            Reached::NoAudio => no_text(false, false),
            Reached::Audio => no_text(false, true),
        },
        Outcome::Cancelled => return None,
    })
}

/// Changes the state and tells the page if it shows. The event goes out under the lock, so events arrive in the order
/// of the changes.
fn update(core: &Core, change: impl FnOnce(&mut State)) {
    let now = Instant::now();
    let mut state = lock(&STATE);
    let before = state.pill(now);
    change(&mut state);
    let pill = state.pill(now);
    if pill == before {
        return;
    }
    state.change += 1;
    if let Some(time) = lasts(&pill) {
        let (app, at) = (core.app.clone(), state.change);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(time).await;
            expire(&crate::core::get(&app), at);
        });
    }
    PillEvent { pill, still: core.settings().ui.reduced_motion }.emit(&core.app).ok();
}

fn expire(core: &Core, change: u64) {
    update(core, |state| state.expire(change));
}

pub fn now(core: &Core) -> PillEvent {
    PillEvent { pill: lock(&STATE).pill(Instant::now()), still: core.settings().ui.reduced_motion }
}

pub fn on_phase(core: &Core, phase: &Phase) {
    let keys = core.settings().hotkeys;
    update(core, |state| state.phase(phase, &keys, Instant::now()));
}

/// Shows more words of a take, as long as it is recorded. Under the lock, so none come after the pill has moved on.
pub fn words(core: &Core, s: SessionId, text: String) {
    if lock(&STATE).listens_to(s) {
        WordsEvent { text }.emit(&core.app).ok();
    }
}

/// Call it for every chunk of a take's audio: only the audio's own clock notices a long silence.
pub fn heard(core: &Core, s: SessionId, voice: bool) {
    update(core, |state| state.heard(s, voice, Instant::now()));
}

pub fn ended(core: &Core, s: SessionId, outcome: &Outcome, row: &DictationRecord, out: &Output, reached: Reached) {
    let mic = || core.mics.name();
    // A take that has text opens for a correction instead.
    let fix = core.settings().hotkeys.fix_last.filter(|_| row.pasted.is_empty());
    let card = card(outcome, &row.delivery, row.app.as_ref(), out, reached, fix, mic);
    update(core, |state| state.end(s, card));
}

/// A take from before the app stopped is in history now.
pub fn recovered(core: &Core) {
    update(core, |state| state.card = Some(Pill::Kept { why: Kept::Restart }));
}

/// False when something else is on screen: try again later.
pub fn skipped_headset(core: &Core, using: String) -> bool {
    let mut shown = false;
    update(core, |state| {
        shown = matches!((&state.doing, &state.card), (Doing::Nothing, None));
        if shown {
            state.card = Some(Pill::OtherMic { using });
        }
    });
    shown
}

/// The user pasted the last text again, which answers a card that says it is only copied.
pub fn pasted_again(core: &Core, delivery: &Delivery, app: Option<&AppId>) {
    let card = on_clipboard(delivery, &core.settings().output, app);
    update(core, |state| {
        if card.is_some() || matches!(state.card, Some(Pill::Copied { .. } | Pill::Rest { .. })) {
            state.card = card;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use vf_core::{InjectMethod, Key};

    const S: SessionId = SessionId(1);
    const NEXT: SessionId = SessionId(2);

    fn keys() -> Hotkeys {
        Hotkeys { hold: Some(Chord(vec![Key::F(9)])), ..Default::default() }
    }

    fn recording(s: SessionId, mode: Mode) -> Phase {
        Phase::Recording { s, mode, since_ms: 0 }
    }

    fn start(at: Instant) -> State {
        let mut state = State { doing: Doing::Nothing, card: None, change: 0 };
        state.phase(&recording(S, Mode::Hold), &keys(), at);
        state
    }

    fn after(from: Instant, ms: u64) -> Instant {
        from + Duration::from_millis(ms)
    }

    fn no_text() -> Pill {
        Pill::NoText { voice: true, kept: true, retry: None }
    }

    #[test]
    fn a_page_that_asks_late_gets_the_running_clock() {
        let t = Instant::now();
        let Pill::Recording { elapsed_ms, latched, .. } = start(t).pill(after(t, 84_000)) else { panic!() };
        assert_eq!((elapsed_ms, latched), (84_000, false));
    }

    #[test]
    fn a_tap_names_the_key_and_keeps_the_clock() {
        let t = Instant::now();
        let mut state = start(t);
        state.phase(&recording(S, Mode::Toggle), &keys(), after(t, 200));
        let want = Pill::Recording { elapsed_ms: 5_000, latched: true, quiet: false, finish: Chord(vec![Key::F(9)]) };
        assert_eq!(state.pill(after(t, 5_000)), want);
    }

    #[test]
    fn a_compositor_bind_does_not_say_tap() {
        let t = Instant::now();
        let mut state = State { doing: Doing::Nothing, card: None, change: 0 };
        state.phase(&recording(S, Mode::Toggle), &keys(), t);
        assert!(matches!(state.pill(t), Pill::Recording { latched: false, .. }));
    }

    #[test]
    fn an_outcome_outlives_its_take_and_then_goes() {
        let t = Instant::now();
        let mut state = start(t);
        state.phase(&Phase::Transcribing { s: S }, &keys(), t);
        assert_eq!(state.pill(t), Pill::Writing);
        state.end(S, Some(Pill::Sent));
        state.phase(&Phase::Idle, &keys(), t);
        assert_eq!(state.pill(t), Pill::Sent);
        state.expire(state.change);
        assert_eq!(state.pill(t), Pill::Hidden);
    }

    #[test]
    fn an_old_timer_does_not_take_away_a_newer_card() {
        let t = Instant::now();
        let mut state = start(t);
        state.end(S, Some(Pill::NoMic));
        state.change += 1;
        state.expire(state.change - 1);
        state.phase(&Phase::Idle, &keys(), t);
        assert_eq!(state.pill(t), Pill::NoMic);
    }

    #[test]
    fn a_take_that_ends_during_the_next_one_never_hides_the_recording() {
        let t = Instant::now();
        for (card, later) in [(Pill::Sent, Pill::Writing), (Pill::NothingHeard, Pill::Writing), (no_text(), no_text())]
        {
            let mut state = start(t);
            state.phase(&recording(NEXT, Mode::Hold), &keys(), t);
            state.end(S, Some(card));
            assert!(matches!(state.pill(t), Pill::Recording { .. }));
            state.phase(&Phase::Transcribing { s: NEXT }, &keys(), t);
            assert_eq!(state.pill(t), later);
        }
    }

    #[test]
    fn a_new_take_clears_the_last_card_and_a_tap_does_not() {
        let t = Instant::now();
        let mut state = start(t);
        state.end(S, Some(no_text()));
        state.phase(&recording(NEXT, Mode::Hold), &keys(), t);
        assert_eq!(state.card, None);
        state.end(S, Some(no_text()));
        state.phase(&recording(NEXT, Mode::Toggle), &keys(), t);
        assert_eq!(state.card, Some(no_text()));
    }

    #[test]
    fn a_microphone_that_is_still_opening_does_not_look_like_recording() {
        let t = Instant::now();
        let mut state = start(t);
        state.phase(&Phase::Starting { s: NEXT }, &keys(), t);
        assert_eq!(state.pill(t), Pill::Hidden);
        state.end(NEXT, Some(Pill::NoMic));
        state.phase(&Phase::Idle, &keys(), t);
        assert_eq!(state.pill(t), Pill::NoMic);
    }

    #[test]
    fn a_minute_without_a_voice_is_said_until_there_is_one() {
        let t = Instant::now();
        let mut state = start(t);
        let mut quiet = |s, voice, ms| {
            state.heard(s, voice, after(t, ms));
            matches!(state.pill(t), Pill::Recording { quiet: true, .. })
        };
        assert!(!quiet(S, false, 59_000));
        assert!(!quiet(NEXT, false, 60_000), "another take's audio");
        assert!(quiet(S, false, 60_000));
        assert!(!quiet(S, true, 61_000));
        assert!(!quiet(S, false, 120_000));
    }

    #[test]
    fn every_outcome_has_its_card() {
        let key = || Some(Chord(vec![Key::F(8)]));
        let show = |outcome: Outcome, delivery: Delivery, reached| {
            card(&outcome, &delivery, None, &Output::default(), reached, key(), || Some("Blue Yeti".into()))
        };
        let try_again = |voice| Some(Pill::NoText { voice, kept: true, retry: key() });
        let pasted = || Delivery::Pasted { method: InjectMethod::VirtualKeyboard };
        let on_clipboard = || Delivery::Copied { reason: String::new() };
        let empty = |why| show(Outcome::Empty { why }, on_clipboard(), Reached::Audio);
        let failed = |reached| show(Outcome::Failed { error: String::new() }, on_clipboard(), reached);
        assert_eq!(show(Outcome::Delivered, pasted(), Reached::Audio), Some(Pill::Sent));
        let sent = Delivery::Sent { method: InjectMethod::VirtualKeyboard };
        assert_eq!(show(Outcome::Delivered, sent, Reached::Audio), Some(Pill::Sent));
        let asked = show(Outcome::Delivered, on_clipboard(), Reached::Audio);
        assert!(matches!(asked, Some(Pill::Copied { failed: false, .. })), "{asked:?}");
        let press = PasteChord::CtrlShiftV;
        let not_pasted = |rest| Delivery::NotPasted { reason: String::new(), press, rest };
        let all = show(Outcome::Delivered, not_pasted(false), Reached::Audio);
        assert_eq!(all, Some(Pill::Copied { press, failed: true }));
        assert_eq!(show(Outcome::Delivered, not_pasted(true), Reached::Audio), Some(Pill::Rest { press }));
        assert_eq!(empty(Empty::NoSpeech), Some(Pill::NothingHeard));
        assert_eq!(empty(Empty::DeadMic), Some(Pill::Silent { mic: Some("Blue Yeti".into()) }));
        assert_eq!(empty(Empty::MissedSpeech), try_again(true));
        assert_eq!(failed(Reached::Audio), try_again(false));
        let missed = Outcome::Empty { why: Empty::MissedSpeech };
        let no_key = card(&missed, &on_clipboard(), None, &Output::default(), Reached::Audio, None, || None);
        assert_eq!(no_key, Some(no_text()));
        assert_eq!(failed(Reached::NoAudio), Some(Pill::NoText { voice: false, kept: false, retry: None }));
        assert_eq!(failed(Reached::NoMic), Some(Pill::NoMic));
        assert_eq!(show(Outcome::TooShort, on_clipboard(), Reached::Audio), Some(Pill::NothingHeard));
        assert_eq!(show(Outcome::Cancelled, on_clipboard(), Reached::Audio), None);
        for why in [Kept::Quiet, Kept::TimeLimit, Kept::MicLost, Kept::DiskError] {
            assert_eq!(show(Outcome::Kept { why }, on_clipboard(), Reached::Audio), Some(Pill::Kept { why }));
        }
    }

    #[test]
    fn a_copied_text_names_the_key_of_the_window_it_was_for() {
        let press = |out: &Output, app: &str| {
            let copied = Delivery::Copied { reason: String::new() };
            match super::on_clipboard(&copied, out, Some(&AppId(app.into()))) {
                Some(Pill::Copied { press, failed: false }) => press,
                other => panic!("{other:?}"),
            }
        };
        let mut out = Output::default();
        let mac = cfg!(target_os = "macos").then_some(PasteChord::CmdV);
        assert_eq!(press(&out, "firefox"), mac.unwrap_or(PasteChord::CtrlV));
        assert_eq!(press(&out, "foot"), mac.unwrap_or(PasteChord::CtrlShiftV));
        out.chord = PasteChord::ShiftInsert;
        assert_eq!(press(&out, "foot"), PasteChord::ShiftInsert);
    }
}
