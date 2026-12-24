use crate::{ComputePref, DeviceKey, Language, ModelId, ProviderId, Result, SessionId};
use serde::{Deserialize, Serialize};
use std::path::Path;

// ---- Models (CONTRACTS §3.4) ----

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

// ---- Speech engine (CONTRACTS §3.5) ----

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

#[async_trait::async_trait]
pub trait SpeechEngine: Send + Sync {
    async fn load(&self, spec: &ModelSpec, path: &Path, compute: ComputePref) -> Result<EngineInfo>;
    async fn begin(&self, s: SessionId, opts: SttOptions) -> Result<()>;
    /// While held: VAD cuts, finished segments decode now.
    async fn push(&self, s: SessionId, pcm16k: Vec<f32>) -> Result<()>;
    /// On release: decode only the tail.
    async fn finish(&self, s: SessionId) -> Result<SttResult>;
    async fn cancel(&self, s: SessionId);
    async fn transcribe_file(
        &self,
        wav: &Path,
        ch: Channel,
        opts: SttOptions,
        progress: tokio::sync::mpsc::Sender<f32>,
    ) -> Result<SttResult>;
    fn partials(&self) -> tokio::sync::broadcast::Receiver<(SessionId, String)>;
}

// ---- Audio (CONTRACTS §3.6) ----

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

// ---- Text generation (CONTRACTS §3.7) ----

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
