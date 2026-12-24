//! Prototype of the take state machine. Pure std; run: rustc --test --edition 2024 take_machine.rs && ./take_machine
use std::collections::VecDeque;

pub type Ms = u64;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TakeId(pub u64); // UUIDv7 in the app: it is also the journal's file name and the row's key

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key { Dictate, DictateAlt }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum By { Held(Key), Latched }

/// The one microphone. A take exists here only while audio can still arrive.
#[derive(Clone, PartialEq, Debug)]
pub enum Mic {
    Closed,
    /// Key is down, the device is starting. No audio yet, and the pill says so.
    Opening { take: TakeId, by: By, since: Ms },
    Live { take: TakeId, by: By, since: Ms, voice: Ms },
    /// Open with no take: the ring fills, so the next take has pre-roll. `None` = this device opens too slowly to close.
    Ring { until: Option<Ms> },
}

/// Everything after the key is up. One take at a time, in order; later ones wait here and never block the mic.
#[derive(Clone, PartialEq, Debug)]
pub enum Pipe {
    Idle,
    Busy { take: TakeId, stage: Stage, due: Ms, waiting: VecDeque<TakeId> },
}
#[derive(Clone, PartialEq, Debug)]
pub enum Stage {
    Decoding { retried: bool },
    Polishing { text: String },
    /// Text is ready but a hold chord is down: pasting now would mix with its modifiers.
    Ready { text: String },
    Delivering { text: String },
}

#[derive(Clone, PartialEq, Debug)]
pub enum Outcome {
    Delivered(Delivery),
    NoSpeech,
    TooShort,
    Cancelled,
    Failed(Fault),
}
#[derive(Clone, PartialEq, Debug)]
pub enum Delivery { Pasted { read_by_target: bool }, Copied { why: String } }
#[derive(Clone, PartialEq, Debug)]
pub enum Fault { MicFailed(String), MicTooSlow, Journal(String), Decode(String), DeliverTimeout }

/// Every completion names its take, so a late one cannot touch another take.
#[derive(Clone, Debug)]
pub enum Event {
    Press(By),
    Release(Key),
    Stop,
    Cancel,
    MicOpened(TakeId),
    MicFailed(TakeId, String),
    Voice(TakeId),
    JournalFailed(TakeId, String),
    Decoded(TakeId, Result<String, Fault>),
    Polished(TakeId, Option<String>),
    Landed(TakeId, Delivery),
    Tick,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Effect {
    OpenMic(TakeId),
    CloseMic,
    /// Journal file and row exist before the first sample; settings, language, target window are frozen here.
    Begin(TakeId),
    Seal(TakeId),
    Decode { take: TakeId, cpu: bool },
    Polish { take: TakeId, text: String },
    Deliver { take: TakeId, text: String },
    /// Writes state, text and error to the take's row. The journal stays on disk until the audio sweep.
    Finish(TakeId, Outcome),
}

#[derive(Clone, Copy)]
pub struct Policy { pub polish: bool, pub linger: Option<Ms>, pub open_limit: Ms, pub min_take: Ms, pub quiet_limit: Ms }

#[derive(Clone, PartialEq, Debug)]
pub struct State { pub mic: Mic, pub pipe: Pipe, pub next: u64 }

const DECODE_DUE: Ms = 30_000;
const POLISH_DUE: Ms = 10_000;
const DELIVER_DUE: Ms = 3_000;

impl State {
    pub fn new() -> State { State { mic: Mic::Closed, pipe: Pipe::Idle, next: 1 } }

    pub fn step(&mut self, ev: Event, p: &Policy, now: Ms) -> Vec<Effect> {
        let mut fx = Vec::new();
        match ev {
            Event::Press(by) => match self.mic.clone() {
                Mic::Closed => self.start(by, false, now, &mut fx),
                Mic::Ring { .. } => self.start(by, true, now, &mut fx),
                // A second press while this take runs is the stop: a toggle, or a hold whose release was lost.
                Mic::Live { .. } => self.seal(p, now, &mut fx),
                Mic::Opening { .. } => {}
            },
            Event::Release(k) => match self.mic.clone() {
                Mic::Live { by: By::Held(h), .. } if h == k => self.seal(p, now, &mut fx),
                Mic::Opening { by: By::Held(h), take, .. } if h == k => {
                    self.mic = Mic::Ring { until: None };
                    fx.push(Effect::Finish(take, Outcome::Failed(Fault::MicTooSlow)));
                }
                _ => {}
            },
            Event::Stop => if let Mic::Live { .. } = self.mic { self.seal(p, now, &mut fx) },
            Event::Cancel => match self.mic.clone() {
                Mic::Live { take, .. } => {
                    self.rest(p, now);
                    fx.extend([Effect::Seal(take), Effect::Finish(take, Outcome::Cancelled)]);
                }
                Mic::Opening { take, .. } => {
                    self.mic = Mic::Closed;
                    fx.extend([Effect::CloseMic, Effect::Finish(take, Outcome::Cancelled)]);
                }
                // Once text is on its way to the window it is too late to cancel.
                _ => if let Pipe::Busy { take, stage, .. } = &self.pipe
                    && !matches!(stage, Stage::Delivering { .. })
                {
                    let t = *take;
                    self.finish(t, Outcome::Cancelled, now, &mut fx);
                },
            },
            Event::MicOpened(t) => if let Mic::Opening { take, by, since } = self.mic && take == t {
                self.mic = Mic::Live { take, by, since, voice: now };
            },
            Event::MicFailed(t, why) => match self.mic.clone() {
                Mic::Opening { take, .. } if take == t => {
                    self.mic = Mic::Closed;
                    fx.push(Effect::Finish(t, Outcome::Failed(Fault::MicFailed(why))));
                }
                // The device went away mid-take: what was heard so far is sealed and decoded.
                Mic::Live { take, .. } if take == t => { self.seal(p, now, &mut fx); self.mic = Mic::Closed; }
                _ => {}
            },
            Event::Voice(t) => if let Mic::Live { take, voice, .. } = &mut self.mic && *take == t { *voice = now },
            Event::JournalFailed(t, _) => if let Mic::Live { take, .. } = self.mic && take == t { self.seal(p, now, &mut fx) },
            Event::Decoded(t, r) => if let Some(Stage::Decoding { retried }) = self.stage(t) {
                match r {
                    Ok(text) if text.trim().is_empty() => self.finish(t, Outcome::NoSpeech, now, &mut fx),
                    Ok(text) if p.polish => {
                        self.set(Stage::Polishing { text: text.clone() }, now + POLISH_DUE);
                        fx.push(Effect::Polish { take: t, text });
                    }
                    Ok(text) => self.ready(text, now, &mut fx),
                    Err(_) if !retried => {
                        self.set(Stage::Decoding { retried: true }, now + DECODE_DUE);
                        fx.push(Effect::Decode { take: t, cpu: true });
                    }
                    Err(f) => self.finish(t, Outcome::Failed(f), now, &mut fx),
                }
            },
            Event::Polished(t, r) => if let Some(Stage::Polishing { text }) = self.stage(t) {
                self.ready(r.unwrap_or(text), now, &mut fx)
            },
            Event::Landed(t, d) => if let Some(Stage::Delivering { .. }) = self.stage(t) {
                self.finish(t, Outcome::Delivered(d), now, &mut fx)
            },
            Event::Tick => {
                match self.mic.clone() {
                    // A held key with a minute of silence is a lost release; a latched take gets five.
                    Mic::Live { by, voice, .. } if now >= voice + p.quiet_limit * if by == By::Latched { 5 } else { 1 } => {
                        self.seal(p, now, &mut fx)
                    }
                    Mic::Opening { take, since, .. } if now >= since + p.open_limit => {
                        self.mic = Mic::Closed;
                        fx.extend([Effect::CloseMic, Effect::Finish(take, Outcome::Failed(Fault::MicTooSlow))]);
                    }
                    Mic::Ring { until: Some(u) } if now >= u => { self.mic = Mic::Closed; fx.push(Effect::CloseMic); }
                    _ => {}
                }
                if let Pipe::Busy { take, stage, due, .. } = self.pipe.clone() && now >= due {
                    match stage {
                        Stage::Decoding { retried: false } => {
                            self.set(Stage::Decoding { retried: true }, now + DECODE_DUE);
                            fx.push(Effect::Decode { take, cpu: true });
                        }
                        Stage::Decoding { .. } => self.finish(take, Outcome::Failed(Fault::Decode("timed out".into())), now, &mut fx),
                        Stage::Polishing { text } | Stage::Ready { text } => self.ready(text, now, &mut fx),
                        Stage::Delivering { .. } => self.finish(take, Outcome::Failed(Fault::DeliverTimeout), now, &mut fx),
                    }
                }
            }
        }
        // A chord came up: text that was waiting for it goes out.
        if let Pipe::Busy { stage: Stage::Ready { text }, .. } = self.pipe.clone() && !self.chord_down() {
            self.ready(text, now, &mut fx);
        }
        fx
    }

    fn start(&mut self, by: By, open: bool, now: Ms, fx: &mut Vec<Effect>) {
        let take = TakeId(self.next);
        self.next += 1;
        fx.push(Effect::Begin(take));
        self.mic = if open { Mic::Live { take, by, since: now, voice: now } } else {
            fx.push(Effect::OpenMic(take));
            Mic::Opening { take, by, since: now }
        };
    }
    fn rest(&mut self, p: &Policy, now: Ms) { self.mic = Mic::Ring { until: p.linger.map(|l| now + l) }; }
    fn seal(&mut self, p: &Policy, now: Ms, fx: &mut Vec<Effect>) {
        let Mic::Live { take, since, .. } = self.mic else { return };
        self.rest(p, now);
        fx.push(Effect::Seal(take));
        if now - since < p.min_take { return fx.push(Effect::Finish(take, Outcome::TooShort)); }
        match &mut self.pipe {
            Pipe::Busy { waiting, .. } => waiting.push_back(take),
            Pipe::Idle => self.decode(take, VecDeque::new(), now, fx),
        }
    }
    fn decode(&mut self, take: TakeId, waiting: VecDeque<TakeId>, now: Ms, fx: &mut Vec<Effect>) {
        self.pipe = Pipe::Busy { take, stage: Stage::Decoding { retried: false }, due: now + DECODE_DUE, waiting };
        fx.push(Effect::Decode { take, cpu: false });
    }
    fn chord_down(&self) -> bool {
        matches!(self.mic, Mic::Opening { by: By::Held(_), .. } | Mic::Live { by: By::Held(_), .. })
    }
    fn stage(&self, t: TakeId) -> Option<Stage> {
        match &self.pipe { Pipe::Busy { take, stage, .. } if *take == t => Some(stage.clone()), _ => None }
    }
    fn set(&mut self, s: Stage, d: Ms) { if let Pipe::Busy { stage, due, .. } = &mut self.pipe { (*stage, *due) = (s, d) } }
    fn ready(&mut self, text: String, now: Ms, fx: &mut Vec<Effect>) {
        let Pipe::Busy { take, .. } = self.pipe else { return };
        if self.chord_down() { return self.set(Stage::Ready { text }, now + 1_000); }
        self.set(Stage::Delivering { text: text.clone() }, now + DELIVER_DUE);
        fx.push(Effect::Deliver { take, text });
    }
    fn finish(&mut self, t: TakeId, o: Outcome, now: Ms, fx: &mut Vec<Effect>) {
        fx.push(Effect::Finish(t, o));
        if let Pipe::Busy { waiting, .. } = std::mem::replace(&mut self.pipe, Pipe::Idle) {
            let mut w = waiting;
            if let Some(next) = w.pop_front() { self.decode(next, w, now, fx); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const P: Policy = Policy { polish: false, linger: Some(20_000), open_limit: 1_500, min_take: 300, quiet_limit: 60_000 };
    fn held() -> Event { Event::Press(By::Held(Key::Dictate)) }

    #[test]
    fn lost_release_second_press_stops_and_pastes_at_once() {
        let mut s = State::new();
        s.step(held(), &P, 0);
        s.step(Event::MicOpened(TakeId(1)), &P, 40);
        s.step(held(), &P, 4_000); // release never came
        let fx = s.step(Event::Decoded(TakeId(1), Ok("hi".into())), &P, 4_050);
        assert_eq!(fx, [Effect::Deliver { take: TakeId(1), text: "hi".into() }]);
    }

    #[test]
    fn speaking_again_while_the_last_take_is_pasting_records() {
        let mut s = State::new();
        s.step(held(), &P, 0);
        s.step(Event::MicOpened(TakeId(1)), &P, 40);
        s.step(Event::Release(Key::Dictate), &P, 2_000);
        assert_eq!(s.step(held(), &P, 2_100), [Effect::Begin(TakeId(2))]);
        assert!(s.step(Event::Decoded(TakeId(1), Ok("one".into())), &P, 2_200).is_empty(), "chord is down: hold the paste");
        let fx = s.step(Event::Release(Key::Dictate), &P, 5_000);
        assert!(fx.contains(&Effect::Deliver { take: TakeId(1), text: "one".into() }), "{fx:?}");
    }

    /// 20,000 random runs: every take that begins gets exactly one outcome, and a sealed long take is decoded or cancelled.
    #[test]
    fn every_take_ends_exactly_once() {
        let mut r = 0x9E37_79B9_7F4A_7C15u64;
        let mut rnd = move |n: u64| { r ^= r << 13; r ^= r >> 7; r ^= r << 17; r % n };
        let mut takes = 0;
        for _ in 0..20_000 {
            let p = Policy { polish: rnd(2) == 0, linger: (rnd(2) == 0).then_some(500), ..P };
            let (mut s, mut now, mut begun, mut ended) = (State::new(), 0, vec![], vec![]);
            let note = |fx: Vec<Effect>, b: &mut Vec<TakeId>, e: &mut Vec<TakeId>| for f in fx {
                match f { Effect::Begin(t) => b.push(t), Effect::Finish(t, _) => e.push(t), _ => {} }
            };
            for _ in 0..40 {
                now += rnd(900);
                let t = TakeId(rnd(s.next) + 1);
                let k = if rnd(4) == 0 { Key::DictateAlt } else { Key::Dictate };
                let ev = match rnd(13) {
                    0 | 1 => Event::Press(By::Held(k)), 2 => Event::Press(By::Latched), 3 | 4 => Event::Release(k),
                    5 => Event::Stop, 6 => Event::Cancel, 7 => Event::MicOpened(t), 8 => Event::MicFailed(t, "gone".into()),
                    9 => Event::Decoded(t, if rnd(3) == 0 { Err(Fault::Decode("x".into())) } else { Ok(["", "hi"][rnd(2) as usize].into()) }),
                    10 => Event::Polished(t, None), 11 => Event::Landed(t, Delivery::Pasted { read_by_target: true }), _ => Event::Tick,
                };
                note(s.step(ev, &p, now), &mut begun, &mut ended);
            }
            // Nothing else answers: ticks alone must end every take (worker dead, clipboard hung, release lost).
            for _ in 0..400 { now += 5_000; note(s.step(Event::Tick, &p, now), &mut begun, &mut ended); }
            ended.sort_by_key(|t| t.0);
            assert_eq!(begun, ended);
            assert!(matches!(s.pipe, Pipe::Idle));
            takes += begun.len();
        }
        println!("{takes} takes, each ended once");
    }
}
