//! Whether a microphone may close when idle: only once 50 takes in a row show that nobody's first word would be lost.
//!
//! **How a clipped first word is detected.** Every take has a stretch at its start that a closed microphone could not
//! have heard. If a voice is in that stretch, the first word counts as clipped.
//! - The microphone was open (it is not proven yet): the stretch runs from the half second kept before the key press to
//!   the press, plus the slowest of the device's last openings, plus [`MARGIN_MS`]. Nothing is lost. It is what closing
//!   would have lost.
//! - The microphone was closed: the stretch before its first sample is gone, so the voice is looked for in the first
//!   [`MARGIN_MS`] of what did arrive. A word cut in half is still going on there.
//! - A word that fits into the opening whole would leave no trace. So an opening longer than [`SLOWEST_OPEN_MS`], less
//!   than a short word, counts as a clip by itself.
//!
//! A voice is judged by level, and the doubtful cases count as a voice: a wrong "clipped" only keeps the microphone open.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use vf_core::{DeviceKey, SAMPLE_RATE};

/// This many takes in a row without a clip, and the device may close.
pub const CLEAN_TAKES: u32 = 50;
pub const MARGIN_MS: u64 = 50;
pub const SLOWEST_OPEN_MS: u64 = 200;
/// How many openings a device is judged by. One slow start of a busy computer is forgotten after this many.
const OPENINGS: usize = 20;

const FRAME_MS: u64 = 10;
const FRAME: usize = SAMPLE_RATE as usize * FRAME_MS as usize / 1000;
/// -60 dBFS. A voice is never quieter, and stands this far above the room.
const FLOOR: f32 = 0.001;
const OVER_ROOM: f32 = 3.0;
/// The share of the take's loud moments that is always a voice, so that a take without a pause, or a loud room, cannot
/// hide one.
const OF_LOUD: f32 = 0.15;
/// A key click is shorter.
const VOICE_FRAMES: usize = 8;
/// A gap this short is part of the word.
const GAP_FRAMES: usize = 2;

/// Finds the voice in a take. Its clock starts at the first sample that is not digital zero.
#[derive(Default)]
pub struct Voice {
    begun: bool,
    partial: Vec<f32>,
    frames: Vec<f32>,
}

impl Voice {
    /// Mono samples at `SAMPLE_RATE`.
    pub fn feed(&mut self, pcm: &[f32]) {
        let skip = if self.begun { 0 } else { pcm.iter().take_while(|v| **v == 0.0).count() };
        self.begun |= skip < pcm.len();
        self.partial.extend_from_slice(&pcm[skip..]);
        let whole = self.partial.len() / FRAME * FRAME;
        for frame in self.partial[..whole].chunks(FRAME) {
            let mean = frame.iter().sum::<f32>() / FRAME as f32;
            self.frames.push((frame.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / FRAME as f32).sqrt());
        }
        self.partial.drain(..whole);
    }

    /// True when somebody spoke before `ms`. Ask when the take is over: the whole of it says how loud the room is.
    pub fn before(&self, ms: u64) -> bool {
        let mut sorted = self.frames.clone();
        sorted.sort_unstable_by(f32::total_cmp);
        let share = |n: usize| sorted.get(sorted.len() * n / 10).copied().unwrap_or(0.0);
        let voice = FLOOR.max((share(1) * OVER_ROOM).min(share(9) * OF_LOUD));
        let end = (ms.div_ceil(FRAME_MS) as usize).min(self.frames.len());
        let (mut run, mut gap, mut from) = (0, 0, 0);
        for (i, level) in self.frames.iter().enumerate() {
            if *level >= voice {
                if run == 0 {
                    from = i;
                }
                (run, gap) = (i + 1 - from, 0);
            } else {
                gap += 1;
                if gap > GAP_FRAMES {
                    run = 0;
                }
            }
            if run >= VOICE_FRAMES && from < end {
                return true;
            }
            if run == 0 && i >= end {
                return false;
            }
        }
        false
    }
}

/// How one device has done so far.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Proof {
    /// Takes in a row without a clipped first word.
    pub clean: u32,
    /// From asking for the microphone to its first sample that is not digital zero, in ms, oldest first.
    pub opened_in: Vec<u64>,
}

impl Proof {
    pub fn slowest(&self) -> Option<u64> {
        self.opened_in.iter().copied().max()
    }

    pub fn may_close(&self) -> bool {
        self.clean >= CLEAN_TAKES && self.slowest().is_some_and(|ms| ms <= SLOWEST_OPEN_MS)
    }

    pub fn opened(&mut self, ms: u64) {
        self.opened_in.push(ms);
        let old = self.opened_in.len().saturating_sub(OPENINGS);
        self.opened_in.drain(..old);
    }

    pub fn take(&mut self, clipped: bool) {
        self.clean = if clipped { 0 } else { self.clean.saturating_add(1) };
    }
}

/// What is remembered about every microphone between two starts of the app.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Proofs {
    /// By device key.
    pub devices: BTreeMap<String, Proof>,
    /// The user has been told that a headset's microphone was skipped.
    pub headset_told: bool,
}

impl Proofs {
    pub fn of(&self, key: &DeviceKey) -> Proof {
        self.devices.get(&key.0).cloned().unwrap_or_default()
    }

    pub(crate) fn entry(&mut self, key: &DeviceKey) -> &mut Proof {
        self.devices.entry(key.0.clone()).or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `(ms, level)` parts of noise.
    fn hear(parts: &[(usize, f32)]) -> Voice {
        let (mut v, mut seed) = (Voice::default(), 7u32);
        let mut pcm = Vec::new();
        for (ms, level) in parts {
            pcm.extend((0..ms * SAMPLE_RATE as usize / 1000).map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed as f32 / u32::MAX as f32 * 2.0 - 1.0) * level
            }));
        }
        pcm.chunks(700).for_each(|c| v.feed(c));
        v
    }

    #[test]
    fn a_voice_is_found_where_it_starts() {
        for (room, voice) in [(0.0005, 0.02), (0.002, 0.1), (0.02, 0.3)] {
            let v = hear(&[(700, room), (600, voice), (400, room), (900, voice), (500, room)]);
            assert!(!v.before(690), "room {room}");
            assert!(v.before(720), "room {room}");
        }
    }

    #[test]
    fn a_word_that_was_already_going_on_counts() {
        assert!(hear(&[(120, 0.1), (400, 0.002), (900, 0.1)]).before(MARGIN_MS));
        assert!(hear(&[(3_000, 0.1)]).before(MARGIN_MS), "no pause to learn the room from");
        assert!(!hear(&[(60, 0.002), (3_000, 0.1)]).before(MARGIN_MS));
    }

    #[test]
    fn a_click_of_the_key_a_quiet_room_and_nothing_at_all_are_not_a_voice() {
        assert!(!hear(&[(100, 0.002), (40, 0.3), (600, 0.002), (900, 0.1)]).before(600));
        assert!(!hear(&[(2_000, 0.0005)]).before(2_000));
        assert!(!hear(&[]).before(500));
    }

    #[test]
    fn a_device_that_sends_zeros_first_is_judged_from_its_first_sound() {
        let v = hear(&[(400, 0.0), (500, 0.1), (500, 0.002)]);
        assert!(v.before(MARGIN_MS));
    }

    #[test]
    fn fifty_in_a_row_prove_a_device_and_one_clip_ends_it() {
        let mut p = Proof::default();
        p.opened(90);
        for _ in 0..CLEAN_TAKES - 1 {
            p.take(false);
        }
        assert!(!p.may_close());
        p.take(false);
        assert!(p.may_close());
        p.take(true);
        assert_eq!((p.clean, p.may_close()), (0, false));
    }

    #[test]
    fn a_slow_opening_keeps_a_device_open_until_it_is_long_ago() {
        let mut p = Proof { clean: CLEAN_TAKES, opened_in: vec![] };
        assert!(!p.may_close(), "no opening was ever measured");
        p.opened(SLOWEST_OPEN_MS + 1);
        for _ in 0..OPENINGS - 1 {
            p.opened(80);
            assert!(!p.may_close());
        }
        p.opened(80);
        assert!(p.may_close());
    }
}
