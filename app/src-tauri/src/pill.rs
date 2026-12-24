//! What the pill shows. This is the one place that decides it: the overlay page draws the last `PillEvent` and has no
//! timers for an outcome. It asks `pill_state` when it loads, so a page that starts in the middle of a take is right.

use crate::core::{Core, lock};
use crate::events::PillEvent;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri_specta::Event;
use vf_core::{AppId, CaptureSource, Chord, Delivery, Mode, OutputMode, PasteChord, Phase, SAMPLE_RATE, SessionId};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub enum Pill {
    Hidden,
    /// `latched`: a tap started it, so pressing `finish` ends it. `quiet`: no sound for a minute.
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
    /// `retry`: the key that tries again.
    NoText {
        kept: bool,
        retry: Option<Chord>,
    },
    Silent {
        mic: Option<String>,
    },
    NothingHeard,
    NoMic,
}

/// How a take ended.
#[derive(Debug, Clone, PartialEq)]
pub enum End {
    Sent,
    Copied { app: Option<AppId> },
    NoText { kept: bool },
    NoMic,
}

/// Below this a press was a slip.
const SHORT: Duration = Duration::from_millis(300);
const QUIET_AFTER: Duration = Duration::from_secs(60);
/// Quieter than this throughout (-70 dBFS) is a muted or dead microphone.
const DEAD_RMS: f32 = 0.0003;
/// A voice is louder than this (-50 dBFS) and stands this far above the quietest moment of the take.
const VOICE_RMS: f32 = 0.003;
const VOICE_OVER_FLOOR: f32 = 3.0;
/// This much voice with no words is missed speech, not silence.
const SPOKE: Duration = Duration::from_millis(300);

struct Take {
    s: SessionId,
    started: Instant,
    ended: Option<Instant>,
    /// It began as a hold, so turning into a toggle means it was tapped.
    held: bool,
    latched: bool,
    quiet: bool,
    sound_at: Instant,
    floor: f32,
    peak: f32,
    voiced: Duration,
}

struct State {
    pill: Pill,
    take: Option<Take>,
    /// The last take that got its outcome before it was seen to record.
    over: Option<SessionId>,
    /// Counts the changes, so a card's timer cannot hide what came after it.
    change: u64,
}

static STATE: Mutex<State> = Mutex::new(State::new());

impl State {
    const fn new() -> Self {
        State { pill: Pill::Hidden, take: None, over: None, change: 0 }
    }

    fn set(&mut self, pill: Pill) -> bool {
        if self.pill == pill {
            return false;
        }
        self.pill = pill;
        self.change += 1;
        true
    }

    /// The pill, with the clock of a running take at `now`.
    fn at(&self, now: Instant) -> Pill {
        let mut pill = self.pill.clone();
        if let (Pill::Recording { elapsed_ms, .. }, Some(t)) = (&mut pill, &self.take) {
            *elapsed_ms = now.duration_since(t.started).as_millis() as u64;
        }
        pill
    }

    fn record(&mut self, s: SessionId, mode: Mode, keys: &vf_core::Hotkeys, now: Instant) -> bool {
        if self.over == Some(s) {
            return false;
        }
        if self.take.as_ref().is_none_or(|t| t.s != s) {
            self.take = Some(Take {
                s,
                started: now,
                ended: None,
                held: mode == Mode::Hold,
                latched: false,
                quiet: false,
                sound_at: now,
                floor: f32::MAX,
                peak: 0.0,
                voiced: Duration::ZERO,
            });
        }
        let Some(t) = self.take.as_mut() else { return false };
        // A take that starts as a toggle without our toggle key came from a compositor's bind. That may end on release,
        // so the pill does not say which key ends it.
        let finish = if t.held { keys.hold.as_ref().or(keys.language_hold.as_ref()) } else { keys.toggle.as_ref() };
        t.latched = mode == Mode::Toggle && finish.is_some();
        let pill = Pill::Recording {
            elapsed_ms: 0,
            latched: t.latched,
            quiet: t.quiet,
            finish: finish.cloned().unwrap_or(Chord(Vec::new())),
        };
        self.set(pill)
    }

    fn write(&mut self, s: SessionId, now: Instant) -> bool {
        let Some(t) = self.take.as_mut().filter(|t| t.s == s) else { return false };
        t.ended.get_or_insert(now);
        self.set(Pill::Writing)
    }

    /// The take is gone. An outcome stays until its time is up.
    fn idle(&mut self) -> bool {
        self.take = None;
        matches!(self.pill, Pill::Recording { .. } | Pill::Writing) && self.set(Pill::Hidden)
    }

    /// True when this changes whether it has been quiet for a minute.
    fn heard(&mut self, s: SessionId, pcm: &[f32], now: Instant) -> bool {
        let Some(t) = self.take.as_mut().filter(|t| t.s == s && !pcm.is_empty()) else { return false };
        let rms = (pcm.iter().map(|v| v * v).sum::<f32>() / pcm.len() as f32).sqrt();
        t.floor = t.floor.min(rms);
        t.peak = t.peak.max(rms);
        if rms >= VOICE_RMS {
            t.sound_at = now;
            if rms >= t.floor * VOICE_OVER_FLOOR {
                t.voiced += Duration::from_secs_f64(pcm.len() as f64 / f64::from(SAMPLE_RATE));
            }
        }
        t.quiet = now.duration_since(t.sound_at) >= QUIET_AFTER;
        let now_quiet = t.quiet;
        let Pill::Recording { quiet, .. } = &mut self.pill else { return false };
        let changed = *quiet != now_quiet;
        *quiet = now_quiet;
        self.change += u64::from(changed);
        changed
    }

    /// Accepts the outcome of the take on screen. One that a cancel or a newer take has replaced shows nothing.
    fn end(&mut self, s: SessionId, pill: Pill) -> bool {
        match &self.take {
            Some(t) if t.s == s => self.take = None,
            // Without a microphone the outcome is known before the take is seen to record.
            None if pill == Pill::NoMic => self.over = Some(s),
            _ => return false,
        }
        self.set(pill)
    }

    /// Why a take has no words, judged by its sound.
    fn empty(&self, s: SessionId, now: Instant, mic: impl FnOnce() -> Option<String>) -> Option<Pill> {
        let t = self.take.as_ref().filter(|t| t.s == s)?;
        Some(if t.ended.unwrap_or(now).duration_since(t.started) < SHORT {
            Pill::NothingHeard
        } else if t.peak < DEAD_RMS {
            Pill::Silent { mic: mic() }
        } else if t.voiced >= SPOKE {
            Pill::NoText { kept: false, retry: None }
        } else {
            Pill::NothingHeard
        })
    }

    fn expire(&mut self, change: u64) -> bool {
        self.change == change && self.set(Pill::Hidden)
    }
}

/// How long an outcome stays.
fn lasts(pill: &Pill) -> Option<Duration> {
    Some(Duration::from_millis(match pill {
        Pill::Hidden | Pill::Recording { .. } | Pill::Writing => return None,
        Pill::Sent => 900,
        Pill::NothingHeard => 2_000,
        Pill::Silent { .. } | Pill::NoMic => 6_000,
        Pill::Copied { .. } | Pill::NoText { .. } => 8_000,
    }))
}

/// The key the user presses to paste by hand. Our own default on Linux, Shift Insert, is not one people know.
fn press(out: &vf_core::Output, app: Option<&AppId>) -> PasteChord {
    let own = app.and_then(|a| out.per_app.iter().find(|o| o.app.0.eq_ignore_ascii_case(&a.0))).and_then(|o| o.chord);
    match own.filter(|c| *c != PasteChord::Auto).unwrap_or(out.chord) {
        PasteChord::Auto if cfg!(target_os = "macos") => PasteChord::CmdV,
        PasteChord::Auto => PasteChord::CtrlV,
        chord => chord,
    }
}

fn copied(core: &Core, app: Option<&AppId>) -> Pill {
    let out = core.settings().output;
    Pill::Copied { press: press(&out, app), failed: out.mode != OutputMode::ClipboardOnly }
}

/// Changes the pill and tells the page. The event goes out under the lock, so events arrive in the order of the changes.
fn update(core: &Core, change: impl FnOnce(&mut State) -> bool) {
    let mut state = lock(&STATE);
    if !change(&mut state) {
        return;
    }
    event(core, &state).emit(&core.app).ok();
    if let Some(time) = lasts(&state.pill) {
        let (app, at) = (core.app.clone(), state.change);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(time).await;
            update(&crate::core::get(&app), |s| s.expire(at));
        });
    }
}

fn event(core: &Core, state: &State) -> PillEvent {
    PillEvent { pill: state.at(Instant::now()), still: core.settings().ui.reduced_motion }
}

pub fn now(core: &Core) -> PillEvent {
    event(core, &lock(&STATE))
}

pub fn on_phase(core: &Core, phase: &Phase) {
    let now = Instant::now();
    match phase {
        Phase::Recording { s, mode, .. } => {
            let keys = core.settings().hotkeys;
            update(core, |state| state.record(*s, *mode, &keys, now));
        }
        Phase::Transcribing { s } | Phase::Cleaning { s, .. } | Phase::Delivering { s } => {
            update(core, |state| state.write(*s, now));
        }
        Phase::Idle | Phase::Failed { .. } => update(core, State::idle),
    }
}

/// Every chunk of a take's audio.
pub fn heard(core: &Core, s: SessionId, pcm: &[f32]) {
    update(core, |state| state.heard(s, pcm, Instant::now()));
}

pub fn ended(core: &Core, s: SessionId, end: End) {
    let pill = match end {
        End::Sent => Pill::Sent,
        End::Copied { app } => copied(core, app.as_ref()),
        End::NoText { kept } => Pill::NoText { kept, retry: core.settings().hotkeys.fix_last.filter(|_| kept) },
        End::NoMic => Pill::NoMic,
    };
    update(core, |state| state.end(s, pill));
}

/// The take came back without words.
pub fn empty(core: &Core, s: SessionId) {
    let mic = || lock(&core.mic).as_ref().map(|m| m.info().name.clone());
    update(core, |state| match state.empty(s, Instant::now(), mic) {
        Some(pill) => state.end(s, pill),
        None => false,
    });
}

/// The user pasted the last text again, which answers a card that says it is only copied.
pub fn pasted_again(core: &Core, delivery: &Delivery, app: Option<&AppId>) {
    let card = matches!(delivery, Delivery::Copied { .. }).then(|| copied(core, app));
    update(core, |state| match (&state.pill, card) {
        (Pill::Hidden | Pill::Copied { .. }, Some(card)) => state.set(card),
        (Pill::Copied { .. }, None) => state.set(Pill::Hidden),
        _ => false,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use vf_core::Key;

    const S: SessionId = SessionId(1);
    const NEXT: SessionId = SessionId(2);

    fn keys() -> vf_core::Hotkeys {
        vf_core::Hotkeys { hold: Some(Chord(vec![Key::F(9)])), ..Default::default() }
    }

    fn recording(at: Instant) -> State {
        let mut state = State::new();
        assert!(state.record(S, Mode::Hold, &keys(), at));
        state
    }

    fn after(from: Instant, ms: u64) -> Instant {
        from + Duration::from_millis(ms)
    }

    /// `ms` of a steady level, in 10 ms chunks.
    fn sound(state: &mut State, from: Instant, ms: u64, level: f32) {
        for i in 0..ms / 10 {
            state.heard(S, &[level; 160], after(from, i * 10));
        }
    }

    fn no_mic_name() -> Option<String> {
        None
    }

    #[test]
    fn a_page_that_asks_late_gets_the_running_clock() {
        let t = Instant::now();
        let state = recording(t);
        let Pill::Recording { elapsed_ms, latched, .. } = state.at(after(t, 84_000)) else { panic!("not recording") };
        assert_eq!((elapsed_ms, latched), (84_000, false));
    }

    #[test]
    fn a_tap_names_the_key_and_keeps_the_clock() {
        let t = Instant::now();
        let mut state = recording(t);
        assert!(state.record(S, Mode::Toggle, &keys(), after(t, 200)));
        let want = Pill::Recording { elapsed_ms: 5_000, latched: true, quiet: false, finish: Chord(vec![Key::F(9)]) };
        assert_eq!(state.at(after(t, 5_000)), want);
    }

    #[test]
    fn a_compositor_bind_does_not_say_tap() {
        let mut state = State::new();
        state.record(S, Mode::Toggle, &keys(), Instant::now());
        assert!(matches!(state.pill, Pill::Recording { latched: false, .. }));
    }

    #[test]
    fn an_outcome_outlives_its_take_and_then_goes() {
        let t = Instant::now();
        let mut state = recording(t);
        assert!(state.write(S, t));
        assert!(!state.write(S, t), "cleaning and delivering look the same");
        assert!(state.end(S, Pill::Sent));
        assert!(!state.write(S, t), "a late phase of the same take");
        assert!(!state.idle());
        assert_eq!(state.pill, Pill::Sent);
        assert!(state.expire(state.change));
        assert_eq!(state.pill, Pill::Hidden);
    }

    #[test]
    fn an_old_timer_does_not_hide_the_next_take() {
        let t = Instant::now();
        let mut state = recording(t);
        state.end(S, Pill::Sent);
        let old = state.change;
        state.record(NEXT, Mode::Hold, &keys(), t);
        assert!(!state.expire(old));
        assert!(matches!(state.pill, Pill::Recording { .. }));
        assert!(!state.end(S, Pill::Sent), "nor does the old take's outcome");
    }

    #[test]
    fn a_cancelled_take_leaves_nothing() {
        let mut state = recording(Instant::now());
        assert!(state.idle());
        assert!(!state.end(S, Pill::Sent));
        assert_eq!(state.pill, Pill::Hidden);
    }

    #[test]
    fn no_microphone_is_said_at_once_and_never_looks_like_recording() {
        let t = Instant::now();
        let mut state = State::new();
        assert!(state.end(S, Pill::NoMic));
        assert!(!state.record(S, Mode::Hold, &keys(), t));
        assert!(!state.write(S, t));
        assert!(!state.idle());
        assert_eq!(state.pill, Pill::NoMic);
        assert!(state.record(NEXT, Mode::Hold, &keys(), t));
    }

    #[test]
    fn a_minute_without_sound_is_said_until_there_is_some() {
        let t = Instant::now();
        let mut state = recording(t);
        assert!(!state.heard(S, &[0.0005; 160], after(t, 59_000)));
        assert!(state.heard(S, &[0.0005; 160], after(t, 60_000)));
        assert!(!state.heard(S, &[0.0005; 160], after(t, 61_000)));
        assert!(matches!(state.pill, Pill::Recording { quiet: true, .. }));
        assert!(state.heard(S, &[0.1; 160], after(t, 62_000)));
        assert!(matches!(state.pill, Pill::Recording { quiet: false, .. }));
    }

    #[test]
    fn an_empty_take_says_why() {
        let t = Instant::now();
        let why = |ms: u64, parts: &[(u64, f32)]| {
            let mut state = recording(t);
            for (ms, level) in parts {
                sound(&mut state, t, *ms, *level);
            }
            state.write(S, after(t, ms));
            state.empty(S, after(t, ms + 5_000), no_mic_name)
        };
        assert_eq!(why(200, &[(200, 0.0)]), Some(Pill::NothingHeard), "a slip, not a dead microphone");
        assert_eq!(why(2_000, &[(2_000, 0.0)]), Some(Pill::Silent { mic: None }));
        assert_eq!(why(2_000, &[]), Some(Pill::Silent { mic: None }), "a microphone that sends nothing at all");
        assert_eq!(why(2_000, &[(2_000, 0.002)]), Some(Pill::NothingHeard), "a quiet room");
        assert_eq!(why(2_000, &[(2_000, 0.02)]), Some(Pill::NothingHeard), "a fan");
        assert_eq!(
            why(2_000, &[(1_000, 0.001), (1_000, 0.05)]),
            Some(Pill::NoText { kept: false, retry: None }),
            "a voice"
        );
        assert_eq!(recording(t).empty(NEXT, t, no_mic_name), None);
    }

    #[test]
    fn the_paste_key_is_one_people_know_unless_they_chose_another() {
        let usual = if cfg!(target_os = "macos") { PasteChord::CmdV } else { PasteChord::CtrlV };
        let mut out = vf_core::Output::default();
        assert_eq!(press(&out, None), usual);
        out.chord = PasteChord::CtrlShiftV;
        assert_eq!(press(&out, None), PasteChord::CtrlShiftV);
    }
}
