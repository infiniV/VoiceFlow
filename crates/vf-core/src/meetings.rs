use crate::{DeviceKind, RecordingId};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum RecordingState {
    Recording,
    Paused,
    Finished,
    /// VoiceFlow closed while recording; the file was repaired at the next start.
    Recovered,
    /// The disk got full, and the recording stopped there.
    OutOfSpace,
    /// The file could not be written any more for another reason, and the recording stopped there.
    WriteFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum JobKind {
    Transcribe,
    Summarize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub enum JobState {
    Idle,
    Queued,
    Running { progress: f32 },
    Done,
    Failed { error: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum Speaker {
    Me,
    Them,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct MeetingSegment {
    pub start_ms: u64,
    pub end_ms: u64,
    pub speaker: Speaker,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Recording {
    pub id: RecordingId,
    pub title: Option<String>,
    pub audio_path: PathBuf,
    pub duration_ms: u64,
    pub channels: u8,
    pub sources: Vec<DeviceKind>,
    pub state: RecordingState,
    pub transcript: JobState,
    pub summary: JobState,
    pub summary_text: Option<String>,
    pub notes: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub imported_from_v1: bool,
}
