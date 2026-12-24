//! The take machine: every dictation from key down to its one outcome. Pure; the runtime actor is its only caller.
//!
//! The microphone and the pipeline behind it are separate, so a new take can record while the last one is pasted. Every
//! wait has a deadline: the clock alone ends any take.

use crate::SessionId;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

type Ms = u64;

/// A press shorter than this is a tap: the take goes on until the next press.
pub const TAP_MS: Ms = 500;
/// A take shorter than this is a slip of the finger.
pub const MIN_TAKE_MS: Ms = 300;
/// Silence after which a held key counts as a lost release.
pub const HELD_QUIET_MS: Ms = 60_000;
pub const LATCHED_QUIET_MS: Ms = 5 * 60_000;
pub const MAX_TAKE_MS: Ms = 30 * 60_000;
const OPEN_DUE: Ms = 5_000;
const DECODE_DUE: Ms = 30_000;
/// Longer than the cleanup request's own timeout.
const POLISH_DUE: Ms = 15_000;
/// Covers the 2 s wait for the hand to leave the keys.
const DELIVER_DUE: Ms = 6_000;
/// A long text goes into a terminal in parts of 700, and each may take its 1.5 s to be read.
const DELIVER_DUE_PER_BYTE: Ms = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum Mode {
    Hold,
    Toggle,
}

/// What the pill and the tray show, derived from [`Machine`]. A take that is recording hides one still in the pipeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub enum Phase {
    Idle,
    /// The key is down and the microphone is not open yet: nothing is heard.
    Starting {
        s: SessionId,
    },
    Recording {
        s: SessionId,
        mode: Mode,
        since_ms: u64,
    },
    Transcribing {
        s: SessionId,
    },
    Cleaning {
        s: SessionId,
        text: String,
    },
    Delivering {
        s: SessionId,
    },
}

/// How a take ended. Its audio is kept for a day whichever it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum Outcome {
    /// Pasted or copied; `DictationRecord::delivery` says which.
    Delivered,
    /// The text is in history and nowhere else.
    Kept {
        why: Kept,
    },
    /// No text came out.
    Empty {
        why: Empty,
    },
    Cancelled,
    Failed {
        error: String,
    },
    /// Under 300 ms. The row and the audio are dropped.
    TooShort,
}

/// Why a text was not pasted: no key press ended the take, so nobody was waiting for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum Kept {
    Quiet,
    TimeLimit,
    MicLost,
    /// The audio file could not be written any more.
    DiskError,
    /// The app stopped during the take; the next start transcribed it.
    Restart,
    /// The user tried a take again from history.
    Retry,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum Empty {
    NoSpeech,
    /// The microphone sent nothing, or digital silence.
    DeadMic,
    /// Something like a voice was there, and no words came out of it.
    MissedSpeech,
}

/// Which talk key started a take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TalkKey {
    Main,
    Language,
}

/// One way to turn a take's audio into text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decode {
    /// Finish the transcript the speech worker started while the user talked.
    Live,
    /// From the audio file, on the CPU, in another worker: the first one failed or hangs.
    Again,
    /// From the audio file without the voice gate, which may have dropped quiet speech.
    Ungated,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    /// Text after rules. `polish` asks for AI cleanup first.
    Text {
        text: String,
        polish: bool,
    },
    Nothing(Empty),
}

/// Every completion names its take, so a late one cannot touch another take.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    KeyDown(TalkKey),
    KeyUp {
        key: TalkKey,
        held_ms: u64,
    },
    TogglePress,
    CliStart,
    CliStop,
    CliToggle,
    Cancel,
    MicOpened(SessionId),
    MicFailed(SessionId, String),
    Voice(SessionId),
    JournalFailed(SessionId, String),
    Decoded {
        s: SessionId,
        how: Decode,
        heard: Result<Heard, String>,
    },
    /// `None` when cleanup failed: the after-rules text goes out.
    Polished {
        s: SessionId,
        text: Option<String>,
    },
    /// The paste did not happen because a new take holds the keys down.
    KeysBusy(SessionId),
    Landed {
        s: SessionId,
        result: Result<(), String>,
    },
    Tick,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cue {
    Start,
    Stop,
    Cancel,
    Error,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Create the take's audio file and its row, and freeze its settings.
    Begin {
        s: SessionId,
        key: TalkKey,
    },
    OpenMic(SessionId),
    /// Stop the capture and close the audio file.
    Seal(SessionId),
    Decode {
        s: SessionId,
        how: Decode,
    },
    Polish {
        s: SessionId,
        text: String,
    },
    Deliver {
        s: SessionId,
        text: String,
    },
    /// Write the outcome to the take's row. Exactly one per `Begin`.
    Finish {
        s: SessionId,
        outcome: Outcome,
    },
    Cue(Cue),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum By {
    Held(TalkKey),
    Latched,
}

/// A take is here only while audio can still arrive, so one take owns the microphone.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Mic {
    Off,
    Opening { s: SessionId, by: By, since: Ms },
    Live { s: SessionId, by: By, since: Ms, voice: Ms },
}

/// A sealed take. `kept` is set when no key press ended it: its text is never pasted.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Job {
    s: SessionId,
    len: Ms,
    kept: Option<Kept>,
}

#[derive(Debug, Clone, PartialEq)]
enum Stage {
    Decoding(Decode),
    Polishing {
        text: String,
    },
    /// The text is ready, and the keys are down for a new take.
    Ready {
        text: String,
    },
    Delivering {
        text: String,
    },
}

/// Everything after the take is sealed: one at a time, in order.
#[derive(Debug, Clone, PartialEq)]
enum Pipe {
    Idle,
    Busy { job: Job, stage: Stage, due: Ms, waiting: VecDeque<Job> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Machine {
    mic: Mic,
    pipe: Pipe,
    next: SessionId,
}

impl Default for Machine {
    fn default() -> Self {
        Machine { mic: Mic::Off, pipe: Pipe::Idle, next: SessionId(1) }
    }
}

impl Machine {
    pub fn step(&mut self, event: Event, now: Ms) -> Vec<Effect> {
        let mut fx = Vec::new();
        self.on(event, now, &mut fx);
        if let Pipe::Busy { stage: Stage::Ready { text }, .. } = &self.pipe
            && !self.key_held()
        {
            let text = text.clone();
            self.ready(text, now, &mut fx);
        }
        fx
    }

    pub fn phase(&self) -> Phase {
        match (&self.mic, &self.pipe) {
            (Mic::Opening { s, .. }, _) => Phase::Starting { s: *s },
            (Mic::Live { s, by, since, .. }, _) => {
                let mode = if *by == By::Latched { Mode::Toggle } else { Mode::Hold };
                Phase::Recording { s: *s, mode, since_ms: *since }
            }
            (Mic::Off, Pipe::Idle) => Phase::Idle,
            (Mic::Off, Pipe::Busy { job, stage, .. }) => match stage {
                Stage::Decoding(_) => Phase::Transcribing { s: job.s },
                Stage::Polishing { text } => Phase::Cleaning { s: job.s, text: text.clone() },
                Stage::Ready { .. } | Stage::Delivering { .. } => Phase::Delivering { s: job.s },
            },
        }
    }

    pub fn is_idle(&self) -> bool {
        self.mic == Mic::Off && self.pipe == Pipe::Idle
    }

    /// The user is holding a talk key for a take: text pasted now would mix with its modifiers.
    pub fn key_held(&self) -> bool {
        matches!(self.mic, Mic::Opening { by: By::Held(_), .. } | Mic::Live { by: By::Held(_), .. })
    }

    pub fn is_opening(&self, take: SessionId) -> bool {
        matches!(self.mic, Mic::Opening { s, .. } if s == take)
    }

    pub fn is_decoding(&self, take: SessionId) -> bool {
        matches!(self.stage(take), Some(Stage::Decoding(_)))
    }

    pub fn is_polishing(&self, take: SessionId) -> bool {
        matches!(self.stage(take), Some(Stage::Polishing { .. }))
    }

    fn on(&mut self, event: Event, now: Ms, fx: &mut Vec<Effect>) {
        match event {
            Event::KeyDown(key) => self.press(By::Held(key), now, fx),
            Event::TogglePress | Event::CliToggle => self.press(By::Latched, now, fx),
            Event::CliStart if self.mic == Mic::Off => self.press(By::Latched, now, fx),
            Event::CliStart => {}
            Event::CliStop => self.end(None, now, fx),
            Event::KeyUp { key, held_ms } => match &mut self.mic {
                Mic::Opening { by, .. } | Mic::Live { by, .. } if *by == By::Held(key) => {
                    if held_ms < TAP_MS {
                        *by = By::Latched;
                    } else {
                        self.end(None, now, fx);
                    }
                }
                _ => {}
            },
            Event::Cancel => self.cancel(now, fx),
            Event::MicOpened(take) => {
                if let Mic::Opening { s, by, since } = self.mic
                    && s == take
                {
                    self.mic = Mic::Live { s, by, since, voice: now };
                    fx.push(Effect::Cue(Cue::Start));
                }
            }
            Event::MicFailed(take, error) | Event::JournalFailed(take, error) if self.is_opening(take) => {
                self.mic = Mic::Off;
                end_with(take, Outcome::Failed { error }, fx);
            }
            Event::MicFailed(take, _) => self.end_live(take, Kept::MicLost, now, fx),
            Event::JournalFailed(take, _) => self.end_live(take, Kept::DiskError, now, fx),
            Event::Voice(take) => {
                if let Mic::Live { s, voice, .. } = &mut self.mic
                    && *s == take
                {
                    *voice = now;
                }
            }
            Event::Decoded { s, how, heard } => {
                if let Some(Stage::Decoding(asked)) = self.stage(s) {
                    self.decoded(*asked, how, heard, now, fx);
                }
            }
            Event::Polished { s, text } => {
                if let Some(Stage::Polishing { text: before }) = self.stage(s) {
                    let text = text.unwrap_or_else(|| before.clone());
                    self.ready(text, now, fx);
                }
            }
            Event::KeysBusy(s) => {
                if let Some(Stage::Delivering { text }) = self.stage(s) {
                    let text = text.clone();
                    self.ready(text, now, fx);
                }
            }
            Event::Landed { s, result } => {
                if let Some(Stage::Delivering { .. }) = self.stage(s) {
                    let outcome = match result {
                        Ok(()) => Outcome::Delivered,
                        Err(error) => Outcome::Failed { error },
                    };
                    self.finish(outcome, now, fx);
                }
            }
            Event::Tick => self.tick(now, fx),
        }
    }

    /// The second press ends any take: a latched one, or a hold whose release was lost.
    fn press(&mut self, by: By, now: Ms, fx: &mut Vec<Effect>) {
        if self.mic != Mic::Off {
            return self.end(None, now, fx);
        }
        let s = self.next;
        self.next = s.next();
        self.mic = Mic::Opening { s, by, since: now };
        let key = if let By::Held(key) = by { key } else { TalkKey::Main };
        fx.extend([Effect::Begin { s, key }, Effect::OpenMic(s)]);
    }

    fn end(&mut self, kept: Option<Kept>, now: Ms, fx: &mut Vec<Effect>) {
        match std::mem::replace(&mut self.mic, Mic::Off) {
            Mic::Off => {}
            Mic::Opening { s, .. } => {
                end_with(s, Outcome::Failed { error: "the microphone did not open in time".into() }, fx)
            }
            Mic::Live { s, since, .. } => {
                fx.extend([Effect::Seal(s), Effect::Cue(Cue::Stop)]);
                let job = Job { s, len: now.saturating_sub(since), kept };
                if kept.is_none() && job.len < MIN_TAKE_MS {
                    return end_with(s, Outcome::TooShort, fx);
                }
                match &mut self.pipe {
                    Pipe::Busy { waiting, .. } => waiting.push_back(job),
                    Pipe::Idle => self.decode(job, VecDeque::new(), now, fx),
                }
            }
        }
    }

    fn end_live(&mut self, take: SessionId, why: Kept, now: Ms, fx: &mut Vec<Effect>) {
        if matches!(self.mic, Mic::Live { s, .. } if s == take) {
            self.end(Some(why), now, fx);
        }
    }

    fn cancel(&mut self, now: Ms, fx: &mut Vec<Effect>) {
        match std::mem::replace(&mut self.mic, Mic::Off) {
            Mic::Opening { s, .. } => {
                fx.push(Effect::Cue(Cue::Cancel));
                end_with(s, Outcome::TooShort, fx);
            }
            Mic::Live { s, since, .. } => {
                let slip = now.saturating_sub(since) < MIN_TAKE_MS;
                fx.extend([Effect::Seal(s), Effect::Cue(Cue::Cancel)]);
                end_with(s, if slip { Outcome::TooShort } else { Outcome::Cancelled }, fx);
            }
            // Once the text is on its way to the window it is too late.
            Mic::Off => {
                if matches!(&self.pipe, Pipe::Busy { stage, .. } if !matches!(stage, Stage::Delivering { .. })) {
                    fx.push(Effect::Cue(Cue::Cancel));
                    self.finish(Outcome::Cancelled, now, fx);
                }
            }
        }
    }

    fn decoded(&mut self, asked: Decode, how: Decode, heard: Result<Heard, String>, now: Ms, fx: &mut Vec<Effect>) {
        match heard {
            // Text is welcome from an attempt that was already given up on.
            Ok(Heard::Text { text, polish: false }) => self.ready(text, now, fx),
            Ok(Heard::Text { text, polish: true }) => {
                if let Pipe::Busy { job, stage, due, .. } = &mut self.pipe {
                    fx.push(Effect::Polish { s: job.s, text: text.clone() });
                    (*stage, *due) = (Stage::Polishing { text }, now + POLISH_DUE);
                }
            }
            _ if how != asked => {}
            Ok(Heard::Nothing(Empty::MissedSpeech)) if how != Decode::Ungated => {
                self.decode_again(Decode::Ungated, now, fx)
            }
            Ok(Heard::Nothing(why)) => self.finish(Outcome::Empty { why }, now, fx),
            Err(error) => self.decode_failed(how, error, now, fx),
        }
    }

    fn decode_failed(&mut self, how: Decode, error: String, now: Ms, fx: &mut Vec<Effect>) {
        match how {
            Decode::Live => self.decode_again(Decode::Again, now, fx),
            Decode::Again => self.finish(Outcome::Failed { error }, now, fx),
            Decode::Ungated => self.finish(Outcome::Empty { why: Empty::MissedSpeech }, now, fx),
        }
    }

    fn tick(&mut self, now: Ms, fx: &mut Vec<Effect>) {
        match self.mic {
            Mic::Opening { since, .. } if now >= since + OPEN_DUE => self.end(None, now, fx),
            Mic::Live { since, .. } if now >= since + MAX_TAKE_MS => self.end(Some(Kept::TimeLimit), now, fx),
            Mic::Live { by, voice, .. } => {
                let limit = if by == By::Latched { LATCHED_QUIET_MS } else { HELD_QUIET_MS };
                if now >= voice + limit {
                    self.end(Some(Kept::Quiet), now, fx);
                }
            }
            _ => {}
        }
        let Pipe::Busy { stage, due, .. } = &self.pipe else { return };
        if now < *due {
            return;
        }
        match stage.clone() {
            Stage::Decoding(how) => self.decode_failed(how, "transcription took too long".into(), now, fx),
            Stage::Polishing { text } => self.ready(text, now, fx),
            // `step` sends it as soon as the key is up, and a held key has its own limit.
            Stage::Ready { .. } => {}
            Stage::Delivering { .. } => {
                self.finish(Outcome::Failed { error: "the paste did not finish".into() }, now, fx)
            }
        }
    }

    fn decode(&mut self, job: Job, waiting: VecDeque<Job>, now: Ms, fx: &mut Vec<Effect>) {
        self.pipe = Pipe::Busy { job, stage: Stage::Decoding(Decode::Live), due: decode_due(job, now), waiting };
        fx.push(Effect::Decode { s: job.s, how: Decode::Live });
    }

    fn decode_again(&mut self, how: Decode, now: Ms, fx: &mut Vec<Effect>) {
        if let Pipe::Busy { job, stage, due, .. } = &mut self.pipe {
            (*stage, *due) = (Stage::Decoding(how), decode_due(*job, now));
            fx.push(Effect::Decode { s: job.s, how });
        }
    }

    fn ready(&mut self, text: String, now: Ms, fx: &mut Vec<Effect>) {
        let held = self.key_held();
        let Pipe::Busy { job, stage, due, .. } = &mut self.pipe else { return };
        if let Some(why) = job.kept {
            return self.finish(Outcome::Kept { why }, now, fx);
        }
        if held {
            *stage = Stage::Ready { text };
        } else {
            fx.push(Effect::Deliver { s: job.s, text: text.clone() });
            let due_in = DELIVER_DUE + DELIVER_DUE_PER_BYTE * text.len() as Ms;
            (*stage, *due) = (Stage::Delivering { text }, now + due_in);
        }
    }

    /// Ends the take in the pipeline and starts on the next one.
    fn finish(&mut self, outcome: Outcome, now: Ms, fx: &mut Vec<Effect>) {
        if let Pipe::Busy { job, mut waiting, .. } = std::mem::replace(&mut self.pipe, Pipe::Idle) {
            end_with(job.s, outcome, fx);
            if let Some(next) = waiting.pop_front() {
                self.decode(next, waiting, now, fx);
            }
        }
    }

    fn stage(&self, take: SessionId) -> Option<&Stage> {
        match &self.pipe {
            Pipe::Busy { job, stage, .. } if job.s == take => Some(stage),
            _ => None,
        }
    }
}

/// A slow machine may need half the length of a long take to decode it.
fn decode_due(job: Job, now: Ms) -> Ms {
    now + DECODE_DUE + job.len / 2
}

fn end_with(s: SessionId, outcome: Outcome, fx: &mut Vec<Effect>) {
    if matches!(
        outcome,
        Outcome::Failed { .. } | Outcome::Empty { why: Empty::DeadMic } | Outcome::Empty { why: Empty::MissedSpeech }
    ) {
        fx.push(Effect::Cue(Cue::Error));
    }
    fx.push(Effect::Finish { s, outcome });
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: SessionId = SessionId(1);
    const S2: SessionId = SessionId(2);
    const DOWN: Event = Event::KeyDown(TalkKey::Main);
    const UP: Event = Event::KeyUp { key: TalkKey::Main, held_ms: TAP_MS };
    const TAPPED: Event = Event::KeyUp { key: TalkKey::Main, held_ms: TAP_MS - 1 };

    /// Plays events at their times; the microphone opens at once.
    fn play(m: &mut Machine, events: Vec<(Ms, Event)>) -> Vec<Effect> {
        let mut last = Vec::new();
        for (at, e) in events {
            last = m.step(e, at);
            if let Some(s) = last.iter().find_map(|f| if let Effect::OpenMic(s) = f { Some(*s) } else { None }) {
                last.extend(m.step(Event::MicOpened(s), at));
            }
        }
        last
    }

    fn after(events: Vec<(Ms, Event)>) -> Machine {
        let mut m = Machine::default();
        play(&mut m, events);
        m
    }

    fn said(s: SessionId, text: &str) -> Event {
        heard(s, Decode::Live, Ok(Heard::Text { text: text.into(), polish: false }))
    }

    fn heard(s: SessionId, how: Decode, heard: Result<Heard, String>) -> Event {
        Event::Decoded { s, how, heard }
    }

    fn deliver(s: SessionId, text: &str) -> Effect {
        Effect::Deliver { s, text: text.into() }
    }

    fn finish(s: SessionId, outcome: Outcome) -> Effect {
        Effect::Finish { s, outcome }
    }

    fn sealed(s: SessionId) -> Vec<Effect> {
        vec![Effect::Seal(s), Effect::Cue(Cue::Stop), Effect::Decode { s, how: Decode::Live }]
    }

    #[test]
    fn the_row_and_the_file_exist_before_the_start_cue() {
        let mut m = Machine::default();
        let begin = Effect::Begin { s: S, key: TalkKey::Language };
        assert_eq!(m.step(Event::KeyDown(TalkKey::Language), 5), [begin, Effect::OpenMic(S)]);
        assert_eq!(m.phase(), Phase::Starting { s: S });
        assert_eq!(m.step(Event::MicOpened(S), 40), [Effect::Cue(Cue::Start)]);
        assert_eq!(m.phase(), Phase::Recording { s: S, mode: Mode::Hold, since_ms: 5 });
    }

    #[test]
    fn a_hold_ends_when_the_key_comes_up() {
        let mut m = after(vec![(0, DOWN)]);
        assert_eq!(m.step(UP, 900), sealed(S));
        assert_eq!(m.phase(), Phase::Transcribing { s: S });
        assert_eq!(m.step(said(S, "hi"), 950), [deliver(S, "hi")]);
        assert_eq!(m.phase(), Phase::Delivering { s: S });
        assert_eq!(m.step(Event::Landed { s: S, result: Ok(()) }, 990), [finish(S, Outcome::Delivered)]);
        assert!(m.is_idle());
    }

    #[test]
    fn a_long_text_has_time_for_all_its_parts() {
        let decoded = vec![(0, DOWN), (900, UP), (1_000, said(S, &"a".repeat(7_000)))];
        // Ten parts that each take the longest wait, 1.5 s, and the gap between two.
        assert_eq!(after(decoded.clone()).step(Event::Tick, 1_000 + 10 * 1_650), []);
        let late = after(decoded).step(Event::Tick, 1_000 + 60_000);
        assert!(
            matches!(&late[..], [Effect::Cue(Cue::Error), Effect::Finish { outcome: Outcome::Failed { .. }, .. }]),
            "{late:?}"
        );
    }

    #[test]
    fn a_tap_latches_and_any_second_press_ends_it() {
        for second in [DOWN, Event::KeyDown(TalkKey::Language), Event::TogglePress, Event::CliToggle, Event::CliStop] {
            let mut m = after(vec![(0, DOWN), (120, TAPPED)]);
            assert_eq!(m.phase(), Phase::Recording { s: S, mode: Mode::Toggle, since_ms: 0 });
            assert_eq!(m.step(second, 1_000), sealed(S));
            assert_eq!(m.step(UP, 1_600), [], "the second press's own release starts nothing");
        }
    }

    #[test]
    fn a_second_press_after_a_lost_release_ends_the_hold_and_pastes() {
        let mut m = after(vec![(0, DOWN)]);
        assert_eq!(m.step(DOWN, 4_000), sealed(S));
        assert_eq!(m.step(said(S, "hi"), 4_050), [deliver(S, "hi")]);
    }

    #[test]
    fn another_keys_release_does_not_end_the_hold() {
        let mut m = after(vec![(0, DOWN), (100, TAPPED), (1_000, DOWN), (1_010, Event::KeyDown(TalkKey::Language))]);
        assert_eq!(m.step(UP, 1_600), []);
        assert!(m.key_held());
    }

    #[test]
    fn talking_again_while_the_last_text_is_pasted_records_and_pastes_both() {
        let mut m = after(vec![(0, DOWN), (2_000, UP), (2_100, said(S, "one"))]);
        assert_eq!(m.phase(), Phase::Delivering { s: S });
        assert_eq!(play(&mut m, vec![(2_150, DOWN)])[0], Effect::Begin { s: S2, key: TalkKey::Main });
        assert_eq!(m.phase(), Phase::Recording { s: S2, mode: Mode::Hold, since_ms: 2_150 });
        assert_eq!(m.step(Event::KeysBusy(S), 2_160), [], "the paste waits for the key");
        let fx = m.step(UP, 5_000);
        assert_eq!(fx, [Effect::Seal(S2), Effect::Cue(Cue::Stop), deliver(S, "one")]);
        let fx = m.step(Event::Landed { s: S, result: Ok(()) }, 5_200);
        assert_eq!(fx, [finish(S, Outcome::Delivered), Effect::Decode { s: S2, how: Decode::Live }]);
        assert_eq!(m.step(said(S2, "two"), 5_300), [deliver(S2, "two")]);
    }

    #[test]
    fn a_latched_take_does_not_hold_up_the_last_paste() {
        let mut m = after(vec![(0, DOWN), (2_000, UP), (2_100, DOWN)]);
        assert_eq!(m.step(said(S, "one"), 2_150), []);
        assert_eq!(m.step(TAPPED, 2_250), [deliver(S, "one")]);
    }

    #[test]
    fn a_take_nobody_ended_is_transcribed_and_never_pasted() {
        let no_disk = || Event::JournalFailed(S, "disk full".into());
        let rows = [
            (vec![(0, DOWN)], HELD_QUIET_MS, Event::Tick, Kept::Quiet),
            (vec![(0, DOWN), (100, TAPPED)], LATCHED_QUIET_MS, Event::Tick, Kept::Quiet),
            (vec![(0, DOWN)], 4_000, Event::MicFailed(S, "unplugged".into()), Kept::MicLost),
            (vec![(0, DOWN)], 100, no_disk(), Kept::DiskError),
        ];
        for (start, at, end, why) in rows {
            let mut m = after(start);
            assert_eq!(m.step(Event::Tick, at - 1), [], "{why:?}");
            assert_eq!(m.step(end, at), sealed(S), "{why:?}");
            assert_eq!(m.step(said(S, "hi"), at + 50), [finish(S, Outcome::Kept { why })]);
        }
    }

    #[test]
    fn talking_keeps_a_take_alive_up_to_half_an_hour() {
        let mut m = after(vec![(0, DOWN)]);
        for at in (0..MAX_TAKE_MS).step_by(50_000) {
            assert_eq!(m.step(Event::Voice(S), at), []);
            assert_eq!(m.step(Event::Tick, at), []);
        }
        assert_eq!(m.step(Event::Tick, MAX_TAKE_MS), sealed(S));
        let limit = Outcome::Kept { why: Kept::TimeLimit };
        assert_eq!(m.step(said(S, "hi"), MAX_TAKE_MS + 1), [finish(S, limit)]);
    }

    #[test]
    fn a_failed_decode_is_tried_once_more_from_the_file() {
        let mut m = after(vec![(0, DOWN), (2_000, UP)]);
        let again = [Effect::Decode { s: S, how: Decode::Again }];
        assert_eq!(m.step(heard(S, Decode::Live, Err("boom".into())), 2_100), again);
        assert_eq!(m.step(heard(S, Decode::Live, Err("late".into())), 2_200), [], "a second answer to the first try");
        let failed = Outcome::Failed { error: "boom".into() };
        let fx = m.step(heard(S, Decode::Again, Err("boom".into())), 2_300);
        assert_eq!(fx, [Effect::Cue(Cue::Error), finish(S, failed)]);

        let mut hung = after(vec![(0, DOWN), (2_000, UP)]);
        assert_eq!(hung.step(Event::Tick, 33_000), again);
        assert_eq!(hung.step(said(S, "late"), 33_100), [deliver(S, "late")], "late text is still the text");
    }

    #[test]
    fn missed_speech_is_decoded_again_without_the_voice_gate() {
        let missed = || Ok(Heard::Nothing(Empty::MissedSpeech));
        let mut m = after(vec![(0, DOWN), (2_000, UP)]);
        let ungated = [Effect::Decode { s: S, how: Decode::Ungated }];
        assert_eq!(m.step(heard(S, Decode::Live, missed()), 2_100), ungated);
        let mut found = m.clone();
        let text = Heard::Text { text: "quiet".into(), polish: false };
        assert_eq!(found.step(heard(S, Decode::Ungated, Ok(text)), 2_200), [deliver(S, "quiet")]);
        for answer in [missed(), Err("boom".into())] {
            let fx = m.clone().step(heard(S, Decode::Ungated, answer), 2_200);
            assert_eq!(
                fx,
                [Effect::Cue(Cue::Error), finish(S, Outcome::Empty { why: Empty::MissedSpeech })],
                "an empty decode on speech ends as missed speech"
            );
        }
    }

    #[test]
    fn silence_and_a_dead_microphone_are_different_outcomes_and_are_not_retried() {
        for why in [Empty::NoSpeech, Empty::DeadMic] {
            let mut m = after(vec![(0, DOWN), (2_000, UP)]);
            let fx = m.step(heard(S, Decode::Live, Ok(Heard::Nothing(why))), 2_100);
            assert_eq!(fx.last(), Some(&finish(S, Outcome::Empty { why })));
            assert_eq!(fx.contains(&Effect::Cue(Cue::Error)), why == Empty::DeadMic);
        }
    }

    #[test]
    fn cleanup_failing_or_hanging_delivers_the_after_rules_text() {
        let polish = Heard::Text { text: "raw".into(), polish: true };
        let mut m = after(vec![(0, DOWN), (2_000, UP)]);
        let fx = m.step(heard(S, Decode::Live, Ok(polish)), 2_100);
        assert_eq!(fx, [Effect::Polish { s: S, text: "raw".into() }]);
        assert_eq!(m.phase(), Phase::Cleaning { s: S, text: "raw".into() });
        let clean = Event::Polished { s: S, text: Some("Clean.".into()) };
        assert_eq!(m.clone().step(clean, 2_200), [deliver(S, "Clean.")]);
        assert_eq!(m.clone().step(Event::Polished { s: S, text: None }, 2_200), [deliver(S, "raw")]);
        assert_eq!(m.step(Event::Tick, 2_100 + POLISH_DUE), [deliver(S, "raw")]);
    }

    #[test]
    fn cancel_ends_the_take_until_its_text_is_on_the_way() {
        let mut m = after(vec![(0, DOWN)]);
        let cue = Effect::Cue(Cue::Cancel);
        let fx = m.clone().step(Event::Cancel, 1_000);
        assert_eq!(fx, [Effect::Seal(S), cue.clone(), finish(S, Outcome::Cancelled)]);
        assert_eq!(m.clone().step(Event::Cancel, 200).last(), Some(&finish(S, Outcome::TooShort)));
        m.step(UP, 1_000);
        assert_eq!(m.clone().step(Event::Cancel, 1_100), [cue, finish(S, Outcome::Cancelled)]);
        m.step(said(S, "hi"), 1_200);
        assert_eq!(m.step(Event::Cancel, 1_300), []);
    }

    #[test]
    fn a_slip_of_the_finger_leaves_nothing() {
        let mut m = after(vec![(0, DOWN), (90, TAPPED)]);
        assert_eq!(m.step(DOWN, 250), [Effect::Seal(S), Effect::Cue(Cue::Stop), finish(S, Outcome::TooShort)]);
    }

    #[test]
    fn a_microphone_or_file_that_never_opens_fails_the_take() {
        let ends = [
            (Event::MicFailed(S, "none".into()), 10),
            (Event::JournalFailed(S, "disk full".into()), 10),
            (Event::Tick, OPEN_DUE),
            (UP, 900),
            (DOWN, 900),
        ];
        for (e, at) in ends {
            let mut m = Machine::default();
            m.step(DOWN, 0);
            let fx = m.step(e.clone(), at);
            assert!(matches!(&fx[..], [_, Effect::Finish { outcome: Outcome::Failed { .. }, .. }]), "{e:?} {fx:?}");
            assert!(m.is_idle());
        }
    }

    #[test]
    fn stop_commands_do_nothing_when_idle_and_start_does_not_stop() {
        for e in [UP, Event::CliStop, Event::Cancel, Event::Tick] {
            assert_eq!(Machine::default().step(e, 0), []);
        }
        let mut m = after(vec![(0, Event::CliStart)]);
        assert_eq!(m.step(Event::CliStart, 1_000), []);
    }

    /// 20,000 random runs: every take that begins ends exactly once, even when only the clock answers in the end, and a
    /// take that no key ended is never pasted.
    #[test]
    fn every_take_ends_exactly_once() {
        let mut r = 0x9E37_79B9_7F4A_7C15u64;
        let mut rnd = move |n: u64| {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            r % n
        };
        #[derive(Default)]
        struct Seen {
            begun: Vec<u64>,
            ended: Vec<u64>,
            pasted: Vec<u64>,
            kept: Vec<u64>,
        }
        let note = |fx: Vec<Effect>, seen: &mut Seen| {
            for f in fx {
                match f {
                    Effect::Begin { s, .. } => seen.begun.push(s.0),
                    Effect::Deliver { s, .. } => seen.pasted.push(s.0),
                    Effect::Finish { s, outcome } => {
                        seen.ended.push(s.0);
                        if matches!(outcome, Outcome::Kept { .. }) {
                            seen.kept.push(s.0);
                        }
                    }
                    _ => {}
                }
            }
        };
        let (mut takes, mut pastes, mut kepts) = (0, 0, 0);
        for _ in 0..20_000 {
            let (mut m, mut now, mut seen) = (Machine::default(), 0, Seen::default());
            for _ in 0..60 {
                now += if rnd(12) == 0 { 40_000 } else { rnd(900) };
                let live = m.next.0.saturating_sub(1);
                let s = SessionId(if rnd(4) == 0 { rnd(m.next.0 + 1) } else { live.saturating_sub(rnd(2)) });
                let key = if rnd(4) == 0 { TalkKey::Language } else { TalkKey::Main };
                let how = [Decode::Live, Decode::Again, Decode::Ungated][rnd(3) as usize];
                let e = match rnd(20) {
                    0 | 1 => Event::KeyDown(key),
                    2 | 3 => Event::KeyUp { key, held_ms: rnd(1_000) },
                    4 => {
                        [Event::TogglePress, Event::CliToggle, Event::CliStart, Event::CliStop][rnd(4) as usize].clone()
                    }
                    5 => Event::Cancel,
                    6..=8 => Event::MicOpened(s),
                    9 => Event::MicFailed(s, "gone".into()),
                    10 => Event::JournalFailed(s, "full".into()),
                    11 => Event::Voice(s),
                    12..=14 => heard(
                        s,
                        how,
                        match rnd(5) {
                            0 => Err("x".into()),
                            1 => Ok(Heard::Nothing(Empty::MissedSpeech)),
                            2 => Ok(Heard::Nothing(Empty::NoSpeech)),
                            n => Ok(Heard::Text { text: "hi".into(), polish: n == 3 }),
                        },
                    ),
                    15 => Event::Polished { s, text: None },
                    16 => Event::KeysBusy(s),
                    17 => Event::Landed { s, result: Ok(()) },
                    _ => Event::Tick,
                };
                note(m.step(e, now), &mut seen);
            }
            // Nothing else answers: a dead worker, a hung clipboard, a lost release.
            for _ in 0..2_000 {
                if m.is_idle() {
                    break;
                }
                now += 5_000;
                note(m.step(Event::Tick, now), &mut seen);
            }
            assert!(m.is_idle(), "{m:?}");
            seen.ended.sort_unstable();
            assert_eq!(seen.begun, seen.ended);
            assert!(!seen.kept.iter().any(|s| seen.pasted.contains(s)));
            (takes, pastes, kepts) = (takes + seen.begun.len(), pastes + seen.pasted.len(), kepts + seen.kept.len());
        }
        assert!(takes > 60_000 && pastes > 2_000 && kepts > 500, "{takes} takes, {pastes} pastes, {kepts} kept");
    }
}
