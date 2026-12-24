use crate::clock::Clock;
use crate::wav::WavWriter;
use anyhow::{Context, anyhow, bail};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use tokio::sync::mpsc;
use vf_core::{CaptureSource, PcmChunk, RecordingState, Result, SAMPLE_RATE};

const FRAMES_PER_MS: i64 = SAMPLE_RATE as i64 / 1000;
const TICK_MS: u64 = 10;
/// Audio is committed this far behind the clock so late chunks still land in place.
const COMMIT_LAG: i64 = 200 * FRAMES_PER_MS;
/// A lane may run this far ahead of the clock before its oldest new samples are dropped.
const MAX_AHEAD: i64 = 15 * FRAMES_PER_MS;
/// A lane whose smallest lag over a window exceeds this gets silence inserted.
const MAX_BEHIND: i64 = 20 * FRAMES_PER_MS;
const LAG_WINDOW: i64 = 1000 * FRAMES_PER_MS;
const CHANNEL_CAPACITY: usize = 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Finished {
    pub path: PathBuf,
    pub duration_ms: u64,
    pub channels: u8,
}

struct Timing {
    start_ms: u64,
    paused_at: Option<u64>,
    paused_total: u64,
}

impl Timing {
    fn elapsed_ms(&self, now: u64) -> u64 {
        let end = self.paused_at.unwrap_or(now).max(self.start_ms);
        (end - self.start_ms).saturating_sub(self.paused_total)
    }
}

struct Shared {
    timing: Mutex<Timing>,
    stop: AtomicBool,
    levels: [AtomicU32; 2],
}

impl Shared {
    fn elapsed_ms(&self, clock: &dyn Clock) -> u64 {
        let now = clock.now_ms();
        self.timing.lock().unwrap().elapsed_ms(now)
    }
}

pub struct Recorder {
    shared: Arc<Shared>,
    clock: Arc<dyn Clock>,
    sources: Vec<Box<dyn CaptureSource>>,
    writer: Option<JoinHandle<Result<u64>>>,
    path: PathBuf,
    channels: u8,
}

impl Recorder {
    /// Two sources write stereo 16 kHz PCM16 (L = mic, R = loopback); one writes mono. At least one is required.
    pub fn start(
        mic: Option<Box<dyn CaptureSource>>,
        loopback: Option<Box<dyn CaptureSource>>,
        path: &Path,
        clock: Arc<dyn Clock>,
    ) -> Result<Recorder> {
        let mut inputs: Vec<(usize, Box<dyn CaptureSource>)> = Vec::new();
        inputs.extend(mic.map(|s| (0, s)));
        inputs.extend(loopback.map(|s| (1, s)));
        if inputs.is_empty() {
            bail!("a meeting recording needs a mic or a loopback source");
        }
        let channels = inputs.len() as u8;
        let wav = WavWriter::create(path, channels as u16)?;
        let shared = Arc::new(Shared {
            timing: Mutex::new(Timing { start_ms: clock.now_ms(), paused_at: None, paused_total: 0 }),
            stop: AtomicBool::new(false),
            levels: [AtomicU32::new(0), AtomicU32::new(0)],
        });
        let mut sources: Vec<Box<dyn CaptureSource>> = Vec::new();
        let mut lanes = Vec::new();
        for (level_slot, mut source) in inputs {
            let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
            if let Err(e) = source.start(tx) {
                for s in &mut sources {
                    let _ = s.stop();
                }
                let _ = std::fs::remove_file(path);
                return Err(e.context(format!("starting {}", source.info().name)));
            }
            sources.push(source);
            lanes.push(Lane::new(rx, level_slot));
        }
        let writer = {
            let (shared, clock) = (shared.clone(), clock.clone());
            std::thread::Builder::new()
                .name("vf-meeting-writer".into())
                .spawn(move || write_loop(lanes, wav, &shared, &*clock))
                .context("spawning the meeting writer")?
        };
        log::info!("meeting recording started: {} ({channels} ch)", path.display());
        Ok(Recorder { shared, clock, sources, writer: Some(writer), path: path.to_path_buf(), channels })
    }

    pub fn pause(&mut self) -> Result<()> {
        let now = self.clock.now_ms();
        let mut t = self.shared.timing.lock().unwrap();
        if t.paused_at.is_none() {
            t.paused_at = Some(now);
        }
        Ok(())
    }

    pub fn resume(&mut self) -> Result<()> {
        let now = self.clock.now_ms();
        let mut t = self.shared.timing.lock().unwrap();
        if let Some(at) = t.paused_at.take() {
            t.paused_total += now.saturating_sub(at);
        }
        Ok(())
    }

    pub fn state(&self) -> RecordingState {
        if self.shared.timing.lock().unwrap().paused_at.is_some() {
            RecordingState::Paused
        } else {
            RecordingState::Recording
        }
    }

    /// Recorded time, excluding pauses.
    pub fn elapsed_ms(&self) -> u64 {
        self.shared.elapsed_ms(&*self.clock)
    }

    /// Latest (mic, loopback) RMS, which are (left, right) in a stereo recording. Zero while paused.
    pub fn levels(&self) -> (f32, f32) {
        let [l, r] = &self.shared.levels;
        (f32::from_bits(l.load(Ordering::Relaxed)), f32::from_bits(r.load(Ordering::Relaxed)))
    }

    pub fn stop(mut self) -> Result<Finished> {
        self.stop_sources();
        self.shared.stop.store(true, Ordering::Release);
        let writer = self.writer.take().expect("writer runs until stop");
        let frames = writer.join().map_err(|_| anyhow!("meeting writer panicked"))??;
        let duration_ms = frames * 1000 / SAMPLE_RATE as u64;
        log::info!("meeting recording stopped: {} ({duration_ms} ms)", self.path.display());
        Ok(Finished { path: self.path.clone(), duration_ms, channels: self.channels })
    }

    fn stop_sources(&mut self) {
        for s in &mut self.sources {
            if let Err(e) = s.stop() {
                log::warn!("stopping {}: {e:#}", s.info().name);
            }
        }
        self.sources.clear();
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if self.writer.is_some() {
            self.stop_sources();
            self.shared.stop.store(true, Ordering::Release);
        }
    }
}

fn write_loop(mut lanes: Vec<Lane>, mut wav: WavWriter, shared: &Shared, clock: &dyn Clock) -> Result<u64> {
    let mut committed: i64 = 0;
    loop {
        let stopping = shared.stop.load(Ordering::Acquire);
        let (paused, now_frames) = {
            let now = clock.now_ms();
            let t = shared.timing.lock().unwrap();
            (t.paused_at.is_some(), t.elapsed_ms(now) as i64 * FRAMES_PER_MS)
        };
        for lane in &mut lanes {
            while let Ok(chunk) = lane.rx.try_recv() {
                lane.push(chunk, now_frames, committed, paused, shared);
            }
        }
        let target = if stopping { now_frames } else { now_frames - COMMIT_LAG };
        if target > committed {
            let n = (target - committed) as usize;
            let views: Vec<&[f32]> = lanes.iter().map(|l| &l.buf[..]).collect();
            wav.write_frames(&views, n)?;
            for lane in &mut lanes {
                let take = lane.buf.len().min(n);
                lane.buf.drain(..take);
                if take < n {
                    lane.starved = true;
                    shared.levels[lane.level_slot].store(0, Ordering::Relaxed);
                }
            }
            committed = target;
        }
        if stopping {
            return wav.finish();
        }
        clock.wait_ms(TICK_MS);
    }
}

/// One input's uncommitted samples, kept aligned to the clock: it drops samples when the source runs ahead (a fast
/// device clock, a pre-roll burst, audio captured while paused) and inserts silence when it falls behind (a slow
/// device clock, a stalled source).
struct Lane {
    rx: mpsc::Receiver<PcmChunk>,
    level_slot: usize,
    buf: Vec<f32>,
    starved: bool,
    min_lag: i64,
    window_start: i64,
}

impl Lane {
    fn new(rx: mpsc::Receiver<PcmChunk>, level_slot: usize) -> Lane {
        Lane { rx, level_slot, buf: Vec::new(), starved: false, min_lag: i64::MAX, window_start: 0 }
    }

    fn push(&mut self, chunk: PcmChunk, now: i64, committed: i64, paused: bool, shared: &Shared) {
        let level = if paused || chunk.samples.is_empty() { 0.0 } else { rms(&chunk.samples) };
        shared.levels[self.level_slot].store(level.to_bits(), Ordering::Relaxed);

        let samples = &chunk.samples[..];
        let start = now - samples.len() as i64;
        if self.starved {
            self.starved = false;
            self.reset_window(now);
            let next = committed + self.buf.len() as i64;
            if start > next {
                self.pad(start - next);
            }
        }
        let next = committed + self.buf.len() as i64;
        let mut skip = 0usize;
        if next > start + MAX_AHEAD {
            skip = ((next - start) as usize).min(samples.len());
        } else {
            self.min_lag = self.min_lag.min((start - next).max(0));
        }
        self.buf.extend_from_slice(&samples[skip..]);
        if now - self.window_start >= LAG_WINDOW {
            if self.min_lag != i64::MAX && self.min_lag > MAX_BEHIND {
                let lag = self.min_lag;
                let at = self.buf.len() - (samples.len() - skip);
                self.buf.splice(at..at, std::iter::repeat_n(0.0, lag as usize));
            }
            self.reset_window(now);
        }
    }

    fn pad(&mut self, frames: i64) {
        self.buf.resize(self.buf.len() + frames as usize, 0.0);
    }

    fn reset_window(&mut self, now: i64) {
        self.min_lag = i64::MAX;
        self.window_start = now;
    }
}

fn rms(samples: &[f32]) -> f32 {
    let (mut sum, mut i) = (0.0f32, 0);
    while i < samples.len() {
        sum += samples[i] * samples[i];
        i += 1;
    }
    (sum / samples.len() as f32).sqrt()
}
