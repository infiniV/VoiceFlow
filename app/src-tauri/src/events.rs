use serde::{Deserialize, Serialize};
use vf_core::{
    CapabilityReport, Delivery, DictationId, DictionaryEntry, JobKind, JobState, ModelId, ModelStatus, Outcome, Phase,
    RecordingId, RecordingState,
};

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
pub struct PhaseEvent(pub Phase);

/// At most 30 Hz, only while recording.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
pub struct LevelEvent {
    pub rms: f32,
}

/// What the pill shows, whenever that changes. `still`: the user asked for reduced motion.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
pub struct PillEvent {
    pub pill: crate::pill::Pill,
    pub still: bool,
}

/// More words of the take that is being recorded, with the spaces between them. Only the pill shows them, and nothing
/// keeps them: the text of the take is found after the key comes up.
#[derive(Clone, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
pub struct WordsEvent {
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
pub struct DeliveredEvent {
    pub text: String,
    pub delivery: Delivery,
}

/// A take ended and its row is written. Also sent for a take that the last run left unfinished.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
pub struct TakeEvent {
    /// `None` when the row could not be saved.
    pub id: Option<DictationId>,
    pub outcome: Outcome,
    /// What to tell the user, if they need to know.
    pub notice: Option<String>,
}

/// At most 10 Hz.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
pub struct ModelEvent {
    pub id: ModelId,
    pub status: ModelStatus,
}

/// At most 10 Hz.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
pub struct MeetingEvent {
    pub id: RecordingId,
    pub state: RecordingState,
    pub elapsed_ms: u64,
    /// `None` for a side that is not recorded.
    pub level_l: Option<f32>,
    pub level_r: Option<f32>,
    /// The call side has been silent for a minute.
    pub call_quiet: bool,
}

/// At most 2 Hz.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
pub struct JobEvent {
    pub id: RecordingId,
    pub kind: JobKind,
    pub state: JobState,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
pub struct CapabilitiesEvent(pub CapabilityReport);

/// At most 4 Hz.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
pub struct UpdateEvent(pub vf_core::Updates);

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
pub struct LearnedEvent(pub DictionaryEntry);
