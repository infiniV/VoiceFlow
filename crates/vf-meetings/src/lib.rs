#![allow(unused_variables, dead_code)] // W0 stub: U1.meetings removes this.
//! Meeting recorder (pause/resume on a monotonic clock, L = mic / R = loopback), crash recovery, the job queue,
//! Me/Them merge and export.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use vf_core::{
    CaptureSource, Channel, ExportFormat, JobKind, JobState, MeetingSegment, Recording, RecordingId, RecordingState,
    Result, SpeechEngine, SttOptions, TextGenerator, TimedText,
};

pub trait Clock: Send + Sync {
    fn now_ms(&self) -> u64;
}

/// `Instant`-based; never goes backwards.
#[derive(Default)]
pub struct MonotonicClock {}

impl Clock for MonotonicClock {
    fn now_ms(&self) -> u64 {
        todo!()
    }
}

pub struct Recorder {}

#[derive(Debug, Clone, PartialEq)]
pub struct Finished {
    pub path: PathBuf,
    pub duration_ms: u64,
    pub channels: u8,
}

impl Recorder {
    /// Two sources write stereo 16 kHz PCM16 (L = mic, R = loopback); one writes mono. At least one is required.
    pub fn start(
        mic: Option<Box<dyn CaptureSource>>,
        loopback: Option<Box<dyn CaptureSource>>,
        path: &Path,
        clock: Arc<dyn Clock>,
    ) -> Result<Recorder> {
        todo!()
    }
    pub fn pause(&mut self) -> Result<()> {
        todo!()
    }
    pub fn resume(&mut self) -> Result<()> {
        todo!()
    }
    pub fn state(&self) -> RecordingState {
        todo!()
    }
    /// Recorded time, excluding pauses.
    pub fn elapsed_ms(&self) -> u64 {
        todo!()
    }
    /// Latest (left, right) RMS.
    pub fn levels(&self) -> (f32, f32) {
        todo!()
    }
    pub fn stop(self) -> Result<Finished> {
        todo!()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Recovered {
    pub id: RecordingId,
    pub duration_ms: u64,
    pub channels: u8,
}

/// Repairs the WAVs of rows left `Recording` or `Paused` by a crash and returns their corrected durations.
pub fn recover(dir: &Path, rows: &[Recording]) -> Vec<Recovered> {
    todo!()
}

#[derive(Debug, Clone)]
pub struct Job {
    pub id: RecordingId,
    pub kind: JobKind,
    pub audio_path: PathBuf,
    pub channels: u8,
    pub opts: SttOptions,
    /// For `Summarize`: the transcript to summarize.
    pub transcript: Option<String>,
    pub summary_prompt: Option<String>,
    pub want_title: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum JobOutput {
    Transcript(Vec<MeetingSegment>),
    Summary { text: String, title: Option<String> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct JobUpdate {
    pub id: RecordingId,
    pub kind: JobKind,
    pub state: JobState,
    /// Set once, with `JobState::Done`.
    pub output: Option<JobOutput>,
}

/// Runs one job at a time. Updates at no more than 2 Hz per job.
pub struct JobQueue {}

impl JobQueue {
    pub fn new(
        engine: Arc<dyn SpeechEngine>,
        llm: Option<Arc<dyn TextGenerator>>,
        updates: tokio::sync::mpsc::Sender<JobUpdate>,
    ) -> JobQueue {
        todo!()
    }
    pub fn set_llm(&self, llm: Option<Arc<dyn TextGenerator>>) {
        todo!()
    }
    pub fn enqueue(&self, job: Job) {
        todo!()
    }
    pub fn cancel(&self, id: RecordingId) {
        todo!()
    }
}

/// Channel results become Me (left) and Them (right) segments ordered by start time.
pub fn merge_channels(left: &[TimedText], right: &[TimedText]) -> Vec<MeetingSegment> {
    todo!()
}

/// Which channels a recording with `channels` needs transcribed.
pub fn channels_for(channels: u8) -> Vec<Channel> {
    todo!()
}

pub fn export(recording: &Recording, segments: &[MeetingSegment], format: ExportFormat) -> String {
    todo!()
}
