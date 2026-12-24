#![allow(unused_variables, dead_code)] // W0 stub: U1.llm removes this.
//! `TextGenerator` for OpenAI-compatible and Anthropic providers, cleanup with a validator, summaries, titles,
//! keyring secrets and the latency probe.

use vf_core::{AppId, LlmRequest, Provider, Result, Style, TextGenerator};

pub struct OpenAiCompatible {}

impl OpenAiCompatible {
    pub fn new(base_url: &str, api_key: Option<String>, model: &str) -> OpenAiCompatible {
        todo!()
    }
}

#[async_trait::async_trait]
impl TextGenerator for OpenAiCompatible {
    async fn complete(&self, req: LlmRequest) -> Result<String> {
        todo!()
    }
}

pub struct Anthropic {}

impl Anthropic {
    pub fn new(base_url: &str, api_key: String, model: &str) -> Anthropic {
        todo!()
    }
}

#[async_trait::async_trait]
impl TextGenerator for Anthropic {
    async fn complete(&self, req: LlmRequest) -> Result<String> {
        todo!()
    }
}

/// Groq, OpenRouter, OpenAI, Cerebras, Ollama, LM Studio, Anthropic (CONTRACTS §3.7).
pub fn presets() -> Vec<Provider> {
    todo!()
}

/// The generator for `provider` with `model`, reading its key from the keyring.
pub fn generator(provider: &Provider, model: &str) -> Result<Box<dyn TextGenerator>> {
    todo!()
}

/// Live model list from the provider's models endpoint.
pub async fn list_models(provider: &Provider) -> Result<Vec<String>> {
    todo!()
}

#[derive(Debug, Clone, Default)]
pub struct CleanupCtx {
    pub style: Style,
    pub app: Option<AppId>,
    pub vocabulary: Vec<String>,
}

/// Cleans `text`; rejects output whose word count differs by more than 40% or that adds content.
pub async fn cleanup(llm: &dyn TextGenerator, text: &str, ctx: &CleanupCtx) -> Result<String> {
    todo!()
}

/// The validator `cleanup` applies.
pub fn validate_cleanup(input: &str, output: &str) -> std::result::Result<(), String> {
    todo!()
}

/// Map-reduce over 12k-token chunks.
pub async fn summarize(llm: &dyn TextGenerator, transcript: &str, prompt: Option<&str>) -> Result<String> {
    todo!()
}

pub async fn title(llm: &dyn TextGenerator, transcript: &str) -> Result<String> {
    todo!()
}

/// Round-trip time of a minimal completion, in ms.
pub async fn probe_latency(llm: &dyn TextGenerator) -> Result<u64> {
    todo!()
}

pub mod secrets {
    //! Keyring service `VoiceFlow`, user `provider:<id>`; a 0600 file only when no keyring exists.
    use vf_core::{ProviderId, Result};

    pub fn get(id: &ProviderId) -> Result<Option<String>> {
        todo!()
    }

    pub fn set(id: &ProviderId, key: &str) -> Result<()> {
        todo!()
    }

    pub fn delete(id: &ProviderId) -> Result<()> {
        todo!()
    }

    /// Moves v1's `VoiceFlow / llm:<preset>` entry to `provider:<id>`. Returns whether one existed.
    pub fn migrate_v1(preset: &str, id: &ProviderId) -> Result<bool> {
        todo!()
    }
}
