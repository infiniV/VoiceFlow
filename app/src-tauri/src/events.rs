use serde::{Deserialize, Serialize};
use vf_core::{
    CapabilityReport, Delivery, DictionaryEntry, JobKind, JobState, ModelId, ModelStatus, Phase, RecordingId,
    RecordingState,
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

/// One per finished VAD segment.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
pub struct PartialEvent {
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
pub struct DeliveredEvent {
    pub text: String,
    pub delivery: Delivery,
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
    pub level_l: f32,
    pub level_r: f32,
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

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type, tauri_specta::Event)]
pub struct LearnedEvent(pub DictionaryEntry);
