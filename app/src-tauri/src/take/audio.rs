//! A take's audio on its way from the microphone to the disk, and what it sounded like.

use crate::core::{Core, lock};
use crate::events::LevelEvent;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri_specta::Event as _;
use tokio::sync::{mpsc, watch};
use vf_core::{Empty, Event, PcmChunk, SAMPLE_RATE, SessionId};

/// An open microphone delivers many times a second, silence included. This long without a chunk and it is gone.
const NO_CHUNKS: Duration = Duration::from_secs(3);
/// The machine gives up on a microphone that is opening after 5 s.
const OPENING: Duration = Duration::from_secs(6);
/// A muted microphone sends only digital zeros. After this much of them the take counts as recording all the same.
const ONLY_ZEROS: usize = SAMPLE_RATE as usize;

const FRAME: usize = 512;
const FRAME_MS: u64 = FRAME as u64 * 1000 / SAMPLE_RATE as u64;
/// Quieter than this throughout (-70 dBFS) is a muted or dead microphone.
const DEAD_RMS: f32 = 0.0003;
/// A voice is louder than this (-50 dBFS) and stands this far above the quietest moment of the take.
const VOICE_RMS: f32 = 0.003;
const VOICE_OVER_FLOOR: f32 = 3.0;
/// This much voice with no words is missed speech, not silence.
const SPOKE_MS: u64 = 300;
/// A gap this long in the voice is a pause, not a breath.
const PAUSE_MS: u64 = 500;
/// How many readings `Heard::levels` gives, whatever the length of the take.
const LEVELS: usize = 256;

/// What a take sounded like, judged by level alone. It errs towards hearing a voice: that costs a second decode, while
/// the other mistake loses words. A steady noise, however loud, is not a voice.
pub struct Heard {
    pub samples: u64,
    partial: Vec<f32>,
    floor: f32,
    peak: f32,
    voiced_ms: u64,
    /// Loudness of every frame.
    frames: Vec<f32>,
    /// Finds a first word that a closed microphone would have clipped.
    pub voice: vf_audio::first_word::Voice,
}

impl Default for Heard {
    fn default() -> Self {
        Heard {
            samples: 0,
            partial: Vec::with_capacity(FRAME),
            floor: f32::MAX,
            peak: 0.0,
            voiced_ms: 0,
            frames: Vec::new(),
            voice: Default::default(),
        }
    }
}

impl Heard {
    /// True when a voice may be in `pcm`.
    pub fn feed(&mut self, pcm: &[f32]) -> bool {
        self.samples += pcm.len() as u64;
        self.voice.feed(pcm);
        self.partial.extend_from_slice(pcm);
        let before = self.voiced_ms;
        let whole = self.partial.len() / FRAME * FRAME;
        for frame in self.partial[..whole].chunks(FRAME) {
            let rms = (frame.iter().map(|v| v * v).sum::<f32>() / FRAME as f32).sqrt();
            self.floor = self.floor.min(rms);
            self.peak = self.peak.max(rms);
            self.frames.push(rms);
            if rms >= VOICE_RMS && rms >= self.floor * VOICE_OVER_FLOOR {
                self.voiced_ms += FRAME_MS;
            }
        }
        self.partial.drain(..whole);
        self.voiced_ms > before
    }

    /// The pauses, as `(start_ms, end_ms)`. Judged when the take is over, so the room is known: a noise the whole take
    /// has under it does not hide them.
    pub fn quiet(&self) -> Vec<(u64, u64)> {
        let mut sorted = self.frames.clone();
        sorted.sort_unstable_by(f32::total_cmp);
        let room = sorted.get(sorted.len() / 10).copied().unwrap_or(0.0);
        let voice = VOICE_RMS.max(room * VOICE_OVER_FLOOR);
        let mut at = 0;
        let runs = self.frames.chunk_by(|a, b| (*a < voice) == (*b < voice));
        runs.filter_map(|run| {
            let from = at;
            at += run.len() as u64 * FRAME_MS;
            (run[0] < voice && at - from >= PAUSE_MS).then_some((from, at))
        })
        .collect()
    }

    /// The whole take in [`LEVELS`] readings, as `Store::set_levels` wants them. Empty without audio.
    pub fn levels(&self) -> Vec<u8> {
        let n = self.frames.len();
        if n == 0 {
            return Vec::new();
        }
        (0..LEVELS)
            .map(|i| {
                let from = i * n / LEVELS;
                let part = &self.frames[from..((i + 1) * n / LEVELS).max(from + 1)];
                let rms = (part.iter().map(|v| v * v).sum::<f32>() / part.len() as f32).sqrt();
                ((20.0 * rms.log10() + 60.0) * 255.0 / 60.0).clamp(0.0, 255.0) as u8
            })
            .collect()
    }

    /// Why a transcript of this audio is empty.
    pub fn nothing(&self) -> Empty {
        if self.peak < DEAD_RMS {
            Empty::DeadMic
        } else if self.voiced_ms >= SPOKE_MS {
            Empty::MissedSpeech
        } else {
            Empty::NoSpeech
        }
    }
}

/// The recording side of one take.
pub struct Recording {
    /// Set before the capture is stopped, so the end of the audio is not mistaken for a lost microphone.
    pub sealed: Arc<AtomicBool>,
    pub heard: Arc<Mutex<Heard>>,
    pub closed: watch::Receiver<bool>,
}

pub async fn wait_closed(mut closed: watch::Receiver<bool>) {
    let _ = closed.wait_for(|c| *c).await;
}

/// Writes every chunk to the take's file before anything else sees it, then passes it to the speech worker. The file
/// never waits for a model to load. `mic` is what the audio comes from, if it is a microphone: until it is live the take
/// only counts as starting, and the first real audio is what says [`Event::MicOpened`].
pub fn record(
    core: Arc<Core>,
    s: SessionId,
    mic: Option<vf_audio::Capture>,
    mut wav: vf_audio::WavWriter,
    mut rx: mpsc::Receiver<PcmChunk>,
    to_stt: mpsc::UnboundedSender<Vec<f32>>,
) -> Recording {
    let (sealed, heard) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Heard::default())));
    let (closed_tx, closed) = watch::channel(false);
    let recording = Recording { sealed: sealed.clone(), heard: heard.clone(), closed };
    tokio::task::spawn_blocking(move || {
        let rt = tokio::runtime::Handle::current();
        let mut meter = vf_audio::LevelMeter::new(30);
        let mut writes = true;
        let mut opened = mic.is_none_or(|m| m.live);
        let mut zeros = 0;
        let mut voice_at: Option<Instant> = None;
        loop {
            let chunk =
                rt.block_on(async { tokio::time::timeout(if opened { NO_CHUNKS } else { OPENING }, rx.recv()).await });
            let lost = match chunk {
                Ok(Some(chunk)) => {
                    if writes && let Err(e) = wav.write(&chunk.samples).and_then(|()| wav.flush()) {
                        log::error!("writing a dictation's audio: {e:#}");
                        writes = false;
                        core.send(Event::JournalFailed(s, format!("{e:#}")));
                    }
                    let voice = lock(&heard).feed(&chunk.samples);
                    if !opened {
                        zeros += chunk.samples.len();
                        opened = zeros >= ONLY_ZEROS || chunk.samples.iter().any(|v| *v != 0.0);
                        if opened {
                            core.send(Event::MicOpened(s));
                        }
                    }
                    crate::pill::heard(&core, s, voice);
                    if voice && voice_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
                        voice_at = Some(Instant::now());
                        core.send(Event::Voice(s));
                    }
                    if let Some(rms) = meter.feed(&chunk.samples, Instant::now()) {
                        LevelEvent { rms }.emit(&core.app).ok();
                    }
                    let _ = to_stt.send(chunk.samples);
                    continue;
                }
                _ if sealed.load(Ordering::Acquire) => break,
                Ok(None) => core.mics.error().unwrap_or_else(|| "the microphone went away".into()),
                Err(_) => "the microphone stopped sending audio".into(),
            };
            log::warn!("take {}: {lost}", s.0);
            if let Some(m) = mic {
                // The next take opens it afresh.
                core.mics.lost(m.id);
            }
            core.send(Event::MicFailed(s, lost));
            break;
        }
        drop(to_stt);
        if let Err(e) = wav.finalize() {
            log::error!("closing a dictation's audio: {e:#}");
        }
        let _ = closed_tx.send(true);
    });
    recording
}

/// `e2e`: plays a WAV as the microphone in real time, then silence, until `stop`.
pub fn feed_file(path: PathBuf, tx: mpsc::Sender<PcmChunk>, stop: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let mut pcm = match vf_stt::worker::read_wav(&path, vf_core::Channel::Mono) {
            Ok(p) => p,
            Err(e) => {
                log::error!("audio file {}: {e:?}", path.display());
                return;
            }
        };
        log::info!("e2e audio file {} ({} samples)", path.display(), pcm.len());
        let step = SAMPLE_RATE as usize / 10;
        let (start, mut ended) = (Instant::now(), false);
        for i in 0u64.. {
            let samples = if pcm.is_empty() { vec![0.0; step] } else { pcm.drain(..step.min(pcm.len())).collect() };
            if tx.blocking_send(PcmChunk { at_ms: i * 100, samples }).is_err() {
                return;
            }
            let due = Duration::from_millis(i * 100 + 100);
            while let Some(wait) = due.checked_sub(start.elapsed()).filter(|w| !w.is_zero()) {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(wait.min(Duration::from_millis(10)));
            }
            if pcm.is_empty() && !ended {
                ended = true;
                #[cfg(feature = "e2e")]
                crate::e2e::events::note("AudioFileEnd", serde_json::json!({ "path": path, "kind": "Dictation" }));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(ms: usize, level: f32, seed: &mut u32) -> Vec<f32> {
        (0..ms * 16)
            .map(|_| {
                *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (*seed as f32 / u32::MAX as f32 * 2.0 - 1.0) * level
            })
            .collect()
    }

    fn judge(parts: &[(usize, f32)]) -> Empty {
        let (mut h, mut seed) = (Heard::default(), 7);
        for (ms, level) in parts {
            for chunk in noise(*ms, *level, &mut seed).chunks(700) {
                h.feed(chunk);
            }
        }
        h.nothing()
    }

    #[test]
    fn silence_a_dead_microphone_and_missed_speech_are_told_apart() {
        let room = 0.004;
        assert_eq!(judge(&[]), Empty::DeadMic, "nothing arrived");
        assert_eq!(judge(&[(9_000, 0.0)]), Empty::DeadMic);
        assert_eq!(judge(&[(9_000, room)]), Empty::NoSpeech);
        assert_eq!(judge(&[(9_000, 0.2)]), Empty::NoSpeech, "a fan is loud and steady");
        assert_eq!(judge(&[(3_000, room), (60, 0.3), (3_000, room)]), Empty::NoSpeech, "a click");
        assert_eq!(judge(&[(1_000, room), (600, 0.05), (1_000, room)]), Empty::MissedSpeech);
    }

    fn hear(parts: &[(usize, f32)]) -> Heard {
        let (mut h, mut seed) = (Heard::default(), 7);
        for (ms, level) in parts {
            h.feed(&noise(*ms, *level, &mut seed));
        }
        h
    }

    #[test]
    fn a_pause_is_found_in_a_quiet_and_in_a_noisy_room() {
        for (room, voice) in [(0.0, 0.1), (0.002, 0.1), (0.02, 0.3)] {
            // A breath of 300 ms is not a pause.
            let h = hear(&[(4_000, voice), (300, room), (4_000, voice), (1_200, room), (4_000, voice)]);
            let quiet = h.quiet();
            assert_eq!(quiet.len(), 1, "room {room}: {quiet:?}");
            let (from, to) = quiet[0];
            assert!(from.abs_diff(8_300) <= 64 && to.abs_diff(9_500) <= 64, "room {room}: {quiet:?}");
        }
        assert!(hear(&[]).quiet().is_empty());
    }

    #[test]
    fn the_loudness_of_a_take_is_always_as_many_readings() {
        assert!(hear(&[]).levels().is_empty());
        for ms in [400, 8_000, 60_000] {
            let l = hear(&[(ms / 2, 0.0), (ms / 2, 0.5)]).levels();
            assert_eq!(l.len(), LEVELS, "{ms} ms");
            // Noise at 0.5 is about -11 dBFS.
            assert!(
                l[..120].iter().all(|v| *v == 0) && l[140..].iter().all(|v| (195..=225).contains(v)),
                "{ms}: {l:?}"
            );
        }
    }

    #[test]
    fn a_voice_is_reported_while_it_lasts() {
        let (mut h, mut seed) = (Heard::default(), 7);
        assert!(!h.feed(&noise(1_024, 0.004, &mut seed)));
        assert!(h.feed(&noise(192, 0.1, &mut seed)));
        assert!(!h.feed(&noise(1_024, 0.004, &mut seed)));
    }
}
