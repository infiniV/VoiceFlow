//! Shapes the UI bridge (CONTRACTS §5) names but §3 does not define.

use crate::{MeetingSegment, ModelSpec, ModelStatus, Recording};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Paths {
    pub data_dir: PathBuf,
    pub db: PathBuf,
    pub models: PathBuf,
    pub recordings: PathBuf,
    pub audio: PathBuf,
    /// One WAV per dictation, from key down until about a day after it ended.
    pub takes: PathBuf,
    pub exports: PathBuf,
    pub logs: PathBuf,
}

impl Paths {
    /// The children CONTRACTS §2 lists, under `data_dir`.
    pub fn under(data_dir: PathBuf) -> Paths {
        Paths {
            db: data_dir.join("voiceflow.db"),
            models: data_dir.join("models"),
            recordings: data_dir.join("recordings"),
            audio: data_dir.join("audio"),
            takes: data_dir.join("takes"),
            exports: data_dir.join("exports"),
            logs: data_dir.join("logs"),
            data_dir,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct ModelRow {
    pub spec: ModelSpec,
    pub status: ModelStatus,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, specta::Type)]
pub struct HistoryQuery {
    pub search: Option<String>,
    pub offset: u32,
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, specta::Type)]
pub struct Stats {
    pub dictations: u64,
    pub words: u64,
    pub audio_ms: u64,
    pub words_today: u64,
    /// Median of t_tail_ms + t_rules_ms + t_paste_ms over the last 100 dictations.
    pub release_to_paste_p50_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, specta::Type)]
pub struct LearningMetrics {
    /// Word edits per 100 pasted words over the window.
    pub edits_per_100_words: f32,
    pub zero_edit_rate: f32,
    pub repeat_error_rate: f32,
    pub active_rules: u32,
    pub candidates: u32,
    /// Number of dictations the rates cover.
    pub window: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct RecordingDetail {
    pub recording: Recording,
    pub segments: Vec<MeetingSegment>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum ExportFormat {
    Txt,
    Md,
    Srt,
    Json,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct ProviderRow {
    pub provider: crate::Provider,
    pub has_key: bool,
    pub preset: bool,
}

/// Why this copy never looks for updates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum UpdatesOff {
    /// Not an installed VoiceFlow.
    NotInstalled,
    /// Built before there was a key to check updates with.
    NoKey,
    /// Built without the updater, for a package manager that does it.
    PackageManager,
}

/// What the updater is doing. Sizes are bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum UpdateState {
    Off(UpdatesOff),
    /// Nothing to say.
    Idle,
    /// The user asked, and there is nothing for this copy.
    Nothing,
    /// It looks once the dictation, meeting or file job is over.
    Waiting,
    Checking,
    /// `paused`: until the dictation, meeting or file job is over.
    Downloading {
        version: String,
        done: u64,
        total: u64,
        paused: bool,
    },
    /// Downloaded and checked. It is installed on quit, or when the user asks.
    Ready {
        version: String,
    },
    /// This copy can't replace itself; the user gets the new one at `link`.
    Available {
        version: String,
        link: String,
    },
    /// The user asked and it did not work. `why` is a sentence for them.
    Failed {
        why: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct Updates {
    pub state: UpdateState,
    /// The version that is running.
    pub version: String,
    /// When the server last gave an answer that could be used, in seconds since 1970.
    pub last_check: Option<u64>,
}
