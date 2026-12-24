use crate::{ComputePref, DeviceKey, Language, ModelId, ProviderId, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct ModelSpec {
    pub id: ModelId,
    pub name: String,
    pub family: ModelFamily,
    pub file: String,
    pub url: String,
    pub mirror: Option<String>,
    pub bytes: u64,
    pub sha256: String,
    pub languages: Vec<String>,
    pub vocabulary: bool,
    pub word_timestamps: bool,
    pub role: ModelRole,
    pub gpu_recommended: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum ModelFamily {
    CohereTranscribe,
    Parakeet,
    Whisper,
    Diarization,
    Vad,
    Qwen3Asr,
    GigaAm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum ModelRole {
    Default,
    LowRam,
    LowEnd,
    Accurate,
    Multilingual,
    Dictionary,
    Aux,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub enum ModelStatus {
    Missing,
    Downloading { done: u64, total: u64, bps: u64 },
    Ready,
    Failed { error: String },
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, specta::Type)]
pub struct SttOptions {
    pub language: Language,
    pub vocabulary: Vec<String>,
    pub word_timestamps: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct TimedText {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, specta::Type)]
pub struct SttTimings {
    pub audio_ms: u64,
    pub decode_ms: u64,
    /// Release to final text.
    pub tail_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct SttResult {
    pub text: String,
    pub language: Option<String>,
    pub segments: Vec<TimedText>,
    pub timings: SttTimings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum Channel {
    Mono,
    Left,
    Right,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct EngineInfo {
    pub model: ModelId,
    /// "cpu", "vulkan:RTX 3060", "metal"
    pub backend: String,
    pub load_ms: u64,
}

/// A finished recording to write down.
#[derive(Debug, Clone, PartialEq)]
pub struct FileJob {
    pub model: ModelSpec,
    pub model_path: PathBuf,
    /// For a model that is not loaded yet, while no model for dictation is chosen. Otherwise that one's setting counts.
    pub compute: ComputePref,
    pub wav: PathBuf,
    pub ch: Channel,
    pub opts: SttOptions,
    /// Where to go on: `Piece::upto` of the last piece that was saved, or 0.
    pub from: u64,
}

/// A part of a recording that has been written down.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Piece {
    /// Everything before this is done, in samples at 16 kHz.
    pub upto: u64,
    /// Of the whole recording, 0 to 1.
    pub progress: f32,
    pub segments: Vec<TimedText>,
}

/// What a meeting needs from the speech worker.
#[async_trait::async_trait]
pub trait SpeechEngine: Send + Sync {
    /// Sends each piece as it is ready. The result holds the segments of them all. Dropping the future stops the job.
    async fn transcribe_file(
        &self,
        job: FileJob,
        pieces: tokio::sync::mpsc::UnboundedSender<Piece>,
    ) -> Result<SttResult>;
}

/// 16 kHz mono f32.
#[derive(Debug, Clone, PartialEq)]
pub struct PcmChunk {
    pub at_ms: u64,
    pub samples: Vec<f32>,
}

pub const SAMPLE_RATE: u32 = 16_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum DeviceKind {
    Mic,
    Loopback,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct DeviceInfo {
    pub key: DeviceKey,
    pub name: String,
    pub kind: DeviceKind,
    pub is_default: bool,
}

pub trait CaptureSource: Send {
    fn info(&self) -> &DeviceInfo;
    fn start(&mut self, tx: tokio::sync::mpsc::Sender<PcmChunk>) -> Result<()>;
    fn stop(&mut self) -> Result<()>;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct LlmRequest {
    pub system: String,
    pub user: String,
    pub max_tokens: u32,
    pub timeout_ms: u64,
}

#[async_trait::async_trait]
pub trait TextGenerator: Send + Sync {
    async fn complete(&self, req: LlmRequest) -> Result<String>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum ProviderKind {
    OpenAiCompatible,
    Anthropic,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Provider {
    pub id: ProviderId,
    pub kind: ProviderKind,
    pub name: String,
    pub base_url: String,
    pub default_model: Option<String>,
}
