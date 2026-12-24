//! The dictation reducer (CONTRACTS §4). Pure: the runtime actor is its only caller.

use crate::{Delivery, SessionId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum Mode {
    Hold,
    Toggle,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub enum Phase {
    Idle,
    Recording {
        s: SessionId,
        mode: Mode,
        since_ms: u64,
    },
    Transcribing {
        s: SessionId,
    },
    /// `text` is the after-rules text, delivered as-is if cleanup fails.
    Cleaning {
        s: SessionId,
        text: String,
    },
    Delivering {
        s: SessionId,
    },
    Failed {
        message: String,
    },
}

impl Phase {
    pub fn session(&self) -> Option<SessionId> {
        match self {
            Phase::Recording { s, .. }
            | Phase::Transcribing { s }
            | Phase::Cleaning { s, .. }
            | Phase::Delivering { s } => Some(*s),
            Phase::Idle | Phase::Failed { .. } => None,
        }
    }
}

/// Which talk key started a take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum TalkKey {
    Main,
    Language,
    Command,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub enum Input {
    HoldDown {
        key: TalkKey,
    },
    HoldUp {
        held_ms: u64,
    },
    TogglePress,
    CliStart,
    CliStop,
    CliToggle,
    Cancel,
    /// `text` is after rules.
    SttDone {
        s: SessionId,
        text: String,
        audio_ms: u64,
    },
    SttFailed {
        s: SessionId,
        error: String,
    },
    CleanupDone {
        s: SessionId,
        text: String,
    },
    CleanupFailed {
        s: SessionId,
    },
    Delivered {
        s: SessionId,
        delivery: Delivery,
    },
    ClearError,
}

impl Input {
    fn session(&self) -> Option<SessionId> {
        match self {
            Input::SttDone { s, .. }
            | Input::SttFailed { s, .. }
            | Input::CleanupDone { s, .. }
            | Input::CleanupFailed { s }
            | Input::Delivered { s, .. } => Some(*s),
            _ => None,
        }
    }

    fn is_start_request(&self) -> bool {
        matches!(
            self,
            Input::HoldDown { .. } | Input::TogglePress | Input::CliStart | Input::CliToggle | Input::CliStop
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum Cue {
    Start,
    Stop,
    Cancel,
    Busy,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub enum Effect {
    BeginCapture { s: SessionId, key: TalkKey },
    EndCapture { s: SessionId },
    AbortCapture { s: SessionId },
    Cleanup { s: SessionId, text: String },
    Deliver { s: SessionId, text: String },
    Persist { s: SessionId },
    Emit(Phase),
    Cue(Cue),
    ClearErrorAfter { ms: u64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Policy {
    pub cleanup: bool,
    pub min_audio_ms: u64,
}

impl Default for Policy {
    fn default() -> Self {
        Policy { cleanup: false, min_audio_ms: 300 }
    }
}

/// A press shorter than this is a tap: the take goes on until the next press.
pub const TAP_MS: u64 = 500;
pub const ERROR_DISPLAY_MS: u64 = 1000;

fn to(next: Phase, mut effects: Vec<Effect>) -> (Phase, Vec<Effect>) {
    effects.push(Effect::Emit(next.clone()));
    (next, effects)
}

fn stay(p: &Phase) -> (Phase, Vec<Effect>) {
    (p.clone(), Vec::new())
}

fn start(mode: Mode, key: TalkKey, s: SessionId, now_ms: u64) -> (Phase, Vec<Effect>) {
    to(Phase::Recording { s, mode, since_ms: now_ms }, vec![Effect::BeginCapture { s, key }, Effect::Cue(Cue::Start)])
}

fn stop(s: SessionId) -> (Phase, Vec<Effect>) {
    to(Phase::Transcribing { s }, vec![Effect::EndCapture { s }, Effect::Cue(Cue::Stop)])
}

fn abort(s: SessionId) -> (Phase, Vec<Effect>) {
    to(Phase::Idle, vec![Effect::AbortCapture { s }, Effect::Cue(Cue::Cancel)])
}

pub fn step(p: &Phase, i: Input, pol: &Policy, next_session: SessionId, now_ms: u64) -> (Phase, Vec<Effect>) {
    if let Some(s) = i.session()
        && p.session() != Some(s)
    {
        return stay(p);
    }
    match (p, i) {
        (Phase::Idle | Phase::Failed { .. }, Input::HoldDown { key }) => start(Mode::Hold, key, next_session, now_ms),
        (Phase::Idle | Phase::Failed { .. }, Input::TogglePress | Input::CliToggle | Input::CliStart) => {
            start(Mode::Toggle, TalkKey::Main, next_session, now_ms)
        }
        (Phase::Failed { .. }, Input::ClearError) => to(Phase::Idle, vec![]),

        (Phase::Recording { s, mode: Mode::Hold, since_ms }, Input::HoldUp { held_ms }) if held_ms < TAP_MS => {
            to(Phase::Recording { s: *s, mode: Mode::Toggle, since_ms: *since_ms }, vec![])
        }
        (Phase::Recording { s, mode: Mode::Hold, .. }, Input::HoldUp { .. }) => stop(*s),
        // The second press ends any take: a latched one, or a hold whose release was lost.
        (Phase::Recording { s, .. }, Input::HoldDown { .. } | Input::TogglePress) => stop(*s),
        (Phase::Recording { s, .. }, Input::CliStop | Input::CliToggle) => stop(*s),
        (Phase::Recording { s, .. }, Input::Cancel) => abort(*s),

        (Phase::Transcribing { s }, Input::SttDone { text, audio_ms, .. }) => {
            if text.trim().is_empty() || audio_ms < pol.min_audio_ms {
                to(Phase::Idle, vec![])
            } else if pol.cleanup {
                to(Phase::Cleaning { s: *s, text: text.clone() }, vec![Effect::Cleanup { s: *s, text }])
            } else {
                to(Phase::Delivering { s: *s }, vec![Effect::Deliver { s: *s, text }])
            }
        }
        (Phase::Transcribing { .. }, Input::SttFailed { error, .. }) => to(
            Phase::Failed { message: error },
            vec![Effect::Cue(Cue::Error), Effect::ClearErrorAfter { ms: ERROR_DISPLAY_MS }],
        ),
        (Phase::Cleaning { s, .. }, Input::CleanupDone { text, .. }) => {
            to(Phase::Delivering { s: *s }, vec![Effect::Deliver { s: *s, text }])
        }
        (Phase::Cleaning { s, text }, Input::CleanupFailed { .. }) => {
            to(Phase::Delivering { s: *s }, vec![Effect::Deliver { s: *s, text: text.clone() }])
        }
        (Phase::Transcribing { s } | Phase::Cleaning { s, .. }, Input::Cancel) => abort(*s),
        (Phase::Delivering { s }, Input::Delivered { .. }) => to(Phase::Idle, vec![Effect::Persist { s: *s }]),

        (Phase::Transcribing { .. } | Phase::Cleaning { .. } | Phase::Delivering { .. }, i) if i.is_start_request() => {
            (p.clone(), vec![Effect::Cue(Cue::Busy)])
        }
        _ => stay(p),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::InjectMethod;

    const S: SessionId = SessionId(7);
    const OTHER: SessionId = SessionId(99);
    const NOW: u64 = 1234;
    const DOWN: Input = Input::HoldDown { key: TalkKey::Main };
    const HELD: Input = Input::HoldUp { held_ms: TAP_MS };
    const TAPPED: Input = Input::HoldUp { held_ms: TAP_MS - 1 };

    fn pol(cleanup: bool) -> Policy {
        Policy { cleanup, min_audio_ms: 300 }
    }

    fn run(p: Phase, i: Input) -> (Phase, Vec<Effect>) {
        step(&p, i, &pol(false), S, NOW)
    }

    fn rec(mode: Mode) -> Phase {
        Phase::Recording { s: S, mode, since_ms: 1 }
    }

    fn done(text: &str, audio_ms: u64) -> Input {
        Input::SttDone { s: S, text: text.into(), audio_ms }
    }

    fn delivered(s: SessionId) -> Input {
        Input::Delivered { s, delivery: Delivery::Pasted { method: InjectMethod::VirtualKeyboard } }
    }

    fn emit(p: &Phase) -> Effect {
        Effect::Emit(p.clone())
    }

    #[test]
    fn idle_hold_down_starts_hold_recording() {
        let (p, e) = run(Phase::Idle, DOWN);
        let want = Phase::Recording { s: S, mode: Mode::Hold, since_ms: NOW };
        assert_eq!(e, vec![Effect::BeginCapture { s: S, key: TalkKey::Main }, Effect::Cue(Cue::Start), emit(&want)]);
        assert_eq!(p, want);
    }

    #[test]
    fn idle_toggle_inputs_start_toggle_recording() {
        for i in [Input::TogglePress, Input::CliToggle, Input::CliStart] {
            let (p, e) = run(Phase::Idle, i.clone());
            let want = Phase::Recording { s: S, mode: Mode::Toggle, since_ms: NOW };
            assert_eq!(p, want, "{i:?}");
            assert_eq!(
                e,
                vec![Effect::BeginCapture { s: S, key: TalkKey::Main }, Effect::Cue(Cue::Start), emit(&want)]
            );
        }
    }

    #[test]
    fn a_tap_keeps_recording_until_the_next_press() {
        assert_eq!(run(rec(Mode::Hold), TAPPED), (rec(Mode::Toggle), vec![emit(&rec(Mode::Toggle))]));
        for second in [DOWN, Input::HoldDown { key: TalkKey::Language }, Input::TogglePress] {
            assert_eq!(run(rec(Mode::Toggle), second), run(rec(Mode::Hold), HELD));
        }
        for end in [TAPPED, HELD] {
            assert_eq!(run(rec(Mode::Toggle), end.clone()), (rec(Mode::Toggle), vec![]));
            let p = Phase::Transcribing { s: S };
            assert_eq!(run(p.clone(), end), (p, vec![]), "the second press's own release");
        }
    }

    #[test]
    fn a_second_press_after_a_lost_release_ends_the_hold() {
        assert_eq!(run(rec(Mode::Hold), DOWN), run(rec(Mode::Hold), HELD));
    }

    #[test]
    fn a_take_knows_which_key_started_it() {
        let (_, e) = run(Phase::Idle, Input::HoldDown { key: TalkKey::Language });
        assert_eq!(e[0], Effect::BeginCapture { s: S, key: TalkKey::Language });
    }

    #[test]
    fn hold_up_ends_hold_recording() {
        let (p, e) = run(rec(Mode::Hold), HELD);
        let want = Phase::Transcribing { s: S };
        assert_eq!(p, want);
        assert_eq!(e, vec![Effect::EndCapture { s: S }, Effect::Cue(Cue::Stop), emit(&want)]);
    }

    #[test]
    fn toggle_inputs_end_toggle_recording() {
        for i in [Input::TogglePress, Input::CliToggle, Input::CliStop] {
            let (p, e) = run(rec(Mode::Toggle), i.clone());
            let want = Phase::Transcribing { s: S };
            assert_eq!(p, want, "{i:?}");
            assert_eq!(e, vec![Effect::EndCapture { s: S }, Effect::Cue(Cue::Stop), emit(&want)]);
        }
    }

    #[test]
    fn cancel_while_recording_aborts() {
        for mode in [Mode::Hold, Mode::Toggle] {
            let (p, e) = run(rec(mode), Input::Cancel);
            assert_eq!(p, Phase::Idle);
            assert_eq!(e, vec![Effect::AbortCapture { s: S }, Effect::Cue(Cue::Cancel), emit(&Phase::Idle)]);
        }
    }

    #[test]
    fn empty_or_short_result_goes_idle_without_history() {
        for i in [done("   ", 5000), done("hello", 299)] {
            let (p, e) = run(Phase::Transcribing { s: S }, i);
            assert_eq!(p, Phase::Idle);
            assert_eq!(e, vec![emit(&Phase::Idle)]);
        }
    }

    #[test]
    fn stt_done_with_cleanup_goes_cleaning() {
        let (p, e) = step(&Phase::Transcribing { s: S }, done("hi there", 900), &pol(true), S, NOW);
        let want = Phase::Cleaning { s: S, text: "hi there".into() };
        assert_eq!(p, want);
        assert_eq!(e, vec![Effect::Cleanup { s: S, text: "hi there".into() }, emit(&want)]);
    }

    #[test]
    fn stt_done_without_cleanup_delivers() {
        let (p, e) = run(Phase::Transcribing { s: S }, done("hi there", 900));
        let want = Phase::Delivering { s: S };
        assert_eq!(p, want);
        assert_eq!(e, vec![Effect::Deliver { s: S, text: "hi there".into() }, emit(&want)]);
    }

    #[test]
    fn stt_failure_flashes_error() {
        let (p, e) = run(Phase::Transcribing { s: S }, Input::SttFailed { s: S, error: "boom".into() });
        let want = Phase::Failed { message: "boom".into() };
        assert_eq!(p, want);
        assert_eq!(e, vec![Effect::Cue(Cue::Error), Effect::ClearErrorAfter { ms: 1000 }, emit(&want)]);
    }

    #[test]
    fn cleanup_done_delivers_cleaned_text() {
        let from = Phase::Cleaning { s: S, text: "raw".into() };
        let (p, e) = run(from, Input::CleanupDone { s: S, text: "Clean.".into() });
        assert_eq!(p, Phase::Delivering { s: S });
        assert_eq!(e, vec![Effect::Deliver { s: S, text: "Clean.".into() }, emit(&p)]);
    }

    #[test]
    fn cleanup_failure_delivers_after_rules_text() {
        let from = Phase::Cleaning { s: S, text: "after rules".into() };
        let (p, e) = run(from, Input::CleanupFailed { s: S });
        assert_eq!(p, Phase::Delivering { s: S });
        assert_eq!(e, vec![Effect::Deliver { s: S, text: "after rules".into() }, emit(&p)]);
    }

    #[test]
    fn delivered_persists_and_goes_idle() {
        let (p, e) = run(Phase::Delivering { s: S }, delivered(S));
        assert_eq!(p, Phase::Idle);
        assert_eq!(e, vec![Effect::Persist { s: S }, emit(&Phase::Idle)]);
    }

    #[test]
    fn clear_error_goes_idle() {
        let (p, e) = run(Phase::Failed { message: "x".into() }, Input::ClearError);
        assert_eq!(p, Phase::Idle);
        assert_eq!(e, vec![emit(&Phase::Idle)]);
    }

    #[test]
    fn busy_phases_cue_busy_on_start_requests() {
        let busy =
            [Phase::Transcribing { s: S }, Phase::Cleaning { s: S, text: "t".into() }, Phase::Delivering { s: S }];
        for p in busy {
            for i in [DOWN, Input::TogglePress, Input::CliStart, Input::CliStop, Input::CliToggle] {
                assert_eq!(run(p.clone(), i.clone()), (p.clone(), vec![Effect::Cue(Cue::Busy)]), "{p:?} {i:?}");
            }
            assert_eq!(run(p.clone(), HELD), (p.clone(), vec![]));
        }
    }

    #[test]
    fn stale_session_events_are_ignored() {
        let phases = [
            Phase::Idle,
            rec(Mode::Hold),
            Phase::Transcribing { s: S },
            Phase::Cleaning { s: S, text: "t".into() },
            Phase::Delivering { s: S },
            Phase::Failed { message: "x".into() },
        ];
        let stale = [
            Input::SttDone { s: OTHER, text: "x".into(), audio_ms: 5000 },
            Input::SttFailed { s: OTHER, error: "x".into() },
            Input::CleanupDone { s: OTHER, text: "x".into() },
            Input::CleanupFailed { s: OTHER },
            delivered(OTHER),
        ];
        for p in &phases {
            for i in &stale {
                assert_eq!(run(p.clone(), i.clone()), (p.clone(), vec![]), "{p:?} {i:?}");
            }
        }
    }

    #[test]
    fn a_press_during_the_error_flash_starts_recording() {
        let (p, _) = run(Phase::Failed { message: "x".into() }, DOWN);
        assert_eq!(p, Phase::Recording { s: S, mode: Mode::Hold, since_ms: NOW });
        assert_eq!(run(p.clone(), Input::ClearError), (p, vec![]));
    }

    #[test]
    fn cancel_while_transcribing_or_cleaning_aborts() {
        for from in [Phase::Transcribing { s: S }, Phase::Cleaning { s: S, text: "t".into() }] {
            let (p, e) = run(from, Input::Cancel);
            assert_eq!(p, Phase::Idle);
            assert_eq!(e, vec![Effect::AbortCapture { s: S }, Effect::Cue(Cue::Cancel), emit(&Phase::Idle)]);
        }
        assert_eq!(run(Phase::Delivering { s: S }, Input::Cancel), (Phase::Delivering { s: S }, vec![]));
    }

    #[test]
    fn idle_ignores_stop_inputs() {
        for i in [HELD, Input::CliStop, Input::Cancel, Input::ClearError] {
            assert_eq!(run(Phase::Idle, i), (Phase::Idle, vec![]));
        }
    }
}
