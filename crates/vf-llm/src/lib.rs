//! `TextGenerator` for OpenAI-compatible and Anthropic providers, cleanup with a validator, summaries, titles,
//! keyring secrets and the latency probe.

mod anthropic;
mod cleanup;
mod http;
mod openai;
pub mod secrets;
mod summary;
pub mod text;

pub use anthropic::{ANTHROPIC_VERSION, Anthropic};
pub use cleanup::{CLEANUP_TIMEOUT_MS, CleanupRejected, cleanup_request};
pub use http::LlmError;
pub use openai::OpenAiCompatible;
pub use summary::{CHUNK_TOKENS, DEFAULT_SUMMARY_PROMPT, summarize_chunked};
pub use text::{chunk_text, estimate_tokens, validate_cleanup_with};

use std::time::Instant;
use vf_core::{AppId, LlmRequest, Provider, ProviderId, ProviderKind, Result, Style, TextGenerator};

const MODELS_TIMEOUT_MS: u64 = 10_000;
const PROBE_TIMEOUT_MS: u64 = 15_000;

fn preset(id: &str, kind: ProviderKind, name: &str, base_url: &str, default_model: Option<&str>) -> Provider {
    Provider {
        id: ProviderId(id.into()),
        kind,
        name: name.into(),
        base_url: base_url.into(),
        default_model: default_model.map(Into::into),
    }
}

/// Groq, OpenRouter, OpenAI, Cerebras, Ollama, LM Studio, Anthropic (CONTRACTS §3.7).
pub fn presets() -> Vec<Provider> {
    use ProviderKind::{Anthropic as A, OpenAiCompatible as O};
    vec![
        preset("groq", O, "Groq", "https://api.groq.com/openai/v1", Some("openai/gpt-oss-20b")),
        preset("openrouter", O, "OpenRouter", "https://openrouter.ai/api/v1", None),
        preset("openai", O, "OpenAI", "https://api.openai.com/v1", None),
        preset("cerebras", O, "Cerebras", "https://api.cerebras.ai/v1", Some("gpt-oss-120b")),
        preset("ollama", O, "Ollama", "http://localhost:11434/v1", None),
        preset("lmstudio", O, "LM Studio", "http://localhost:1234/v1", None),
        preset("anthropic", A, "Anthropic", "https://api.anthropic.com/v1", Some("claude-haiku-5-5")),
    ]
}

/// What a model is for; only the suggested default differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Cleanup,
    Summary,
}

/// The preset's suggested model for `purpose` (Anthropic: `claude-haiku-5-5` cleanup, `claude-sonnet-5-5` summaries).
pub fn suggested_model(provider: &Provider, purpose: Purpose) -> Option<String> {
    match (provider.kind, purpose) {
        (ProviderKind::Anthropic, Purpose::Summary) if provider.id.0 == "anthropic" => Some("claude-sonnet-5-5".into()),
        _ => provider.default_model.clone(),
    }
}

fn resolve_model(provider: &Provider, model: &str) -> Result<String> {
    let model = model.trim();
    if !model.is_empty() {
        return Ok(model.to_owned());
    }
    provider.default_model.clone().ok_or_else(|| anyhow::anyhow!("no model chosen for {}", provider.name))
}

/// Keyless local servers (Ollama, LM Studio) must keep working when the keyring is locked or broken.
fn stored_key(provider: &Provider) -> Result<Option<String>> {
    match (secrets::get(&provider.id), provider.kind) {
        (Ok(key), _) => Ok(key),
        (Err(e), ProviderKind::OpenAiCompatible) => {
            log::warn!(target: "llm", "reading the key for {} failed, continuing without one: {e:#}", provider.name);
            Ok(None)
        }
        (Err(e), ProviderKind::Anthropic) => Err(e),
    }
}

/// The generator for `provider` with `model`, reading its key from the keyring.
pub fn generator(provider: &Provider, model: &str) -> Result<Box<dyn TextGenerator>> {
    generator_with_key(provider, model, stored_key(provider)?)
}

/// [`generator`] with an explicit key (`None` for keyless local servers).
pub fn generator_with_key(provider: &Provider, model: &str, key: Option<String>) -> Result<Box<dyn TextGenerator>> {
    let model = resolve_model(provider, model)?;
    Ok(match provider.kind {
        ProviderKind::OpenAiCompatible => Box::new(OpenAiCompatible::new(&provider.base_url, key, &model)),
        ProviderKind::Anthropic => {
            let key = key
                .filter(|k| !k.is_empty())
                .ok_or_else(|| anyhow::anyhow!("no API key stored for {}", provider.name))?;
            Box::new(Anthropic::new(&provider.base_url, key, &model))
        }
    })
}

/// Live model list from the provider's models endpoint.
pub async fn list_models(provider: &Provider) -> Result<Vec<String>> {
    list_models_with_key(provider, stored_key(provider)?).await
}

/// [`list_models`] with an explicit key.
pub async fn list_models_with_key(provider: &Provider, key: Option<String>) -> Result<Vec<String>> {
    match provider.kind {
        ProviderKind::OpenAiCompatible => {
            OpenAiCompatible::new(&provider.base_url, key, "").models(MODELS_TIMEOUT_MS).await
        }
        ProviderKind::Anthropic => {
            let key = key
                .filter(|k| !k.is_empty())
                .ok_or_else(|| anyhow::anyhow!("no API key stored for {}", provider.name))?;
            Anthropic::new(&provider.base_url, key, "").models(MODELS_TIMEOUT_MS).await
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CleanupCtx {
    pub style: Style,
    pub app: Option<AppId>,
    pub vocabulary: Vec<String>,
}

/// Cleans `text`; rejects output whose word count differs by more than 40% or that adds content.
/// A rejection is a [`CleanupRejected`] inside the error.
pub async fn cleanup(llm: &dyn TextGenerator, text: &str, ctx: &CleanupCtx) -> Result<String> {
    cleanup::cleanup(llm, text, ctx).await
}

/// The validator `cleanup` applies.
pub fn validate_cleanup(input: &str, output: &str) -> std::result::Result<(), String> {
    text::validate_cleanup_with(input, output, &[])
}

/// Map-reduce over 12k-token chunks.
pub async fn summarize(llm: &dyn TextGenerator, transcript: &str, prompt: Option<&str>) -> Result<String> {
    summary::summarize_chunked(llm, transcript, prompt, CHUNK_TOKENS).await
}

pub async fn title(llm: &dyn TextGenerator, transcript: &str) -> Result<String> {
    summary::title(llm, transcript).await
}

/// Round-trip time of a minimal completion, in ms.
pub async fn probe_latency(llm: &dyn TextGenerator) -> Result<u64> {
    let req = LlmRequest {
        system: "Reply with the single word OK.".into(),
        user: "ping".into(),
        max_tokens: 256,
        timeout_ms: PROBE_TIMEOUT_MS,
    };
    let start = Instant::now();
    llm.complete(req).await?;
    Ok(start.elapsed().as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_match_contract() {
        let p = presets();
        let ids: Vec<&str> = p.iter().map(|p| p.id.0.as_str()).collect();
        assert_eq!(ids, ["groq", "openrouter", "openai", "cerebras", "ollama", "lmstudio", "anthropic"]);
        let by = |id: &str| p.iter().find(|p| p.id.0 == id).unwrap().clone();
        assert_eq!(by("ollama").base_url, "http://localhost:11434/v1");
        assert_eq!(by("lmstudio").base_url, "http://localhost:1234/v1");
        let a = by("anthropic");
        assert_eq!(a.kind, ProviderKind::Anthropic);
        assert_eq!(suggested_model(&a, Purpose::Cleanup).as_deref(), Some("claude-haiku-5-5"));
        assert_eq!(suggested_model(&a, Purpose::Summary).as_deref(), Some("claude-sonnet-5-5"));
        assert!(p.iter().filter(|p| p.id.0 != "anthropic").all(|p| p.kind == ProviderKind::OpenAiCompatible));
    }

    #[test]
    fn generator_needs_a_key_for_anthropic_only() {
        let p = presets();
        let ollama = p.iter().find(|p| p.id.0 == "ollama").unwrap();
        let anthropic = p.iter().find(|p| p.id.0 == "anthropic").unwrap();
        assert!(generator_with_key(ollama, "llama3.2", None).is_ok());
        assert!(generator_with_key(ollama, "", None).is_err());
        assert!(generator_with_key(anthropic, "", None).is_err());
        assert!(generator_with_key(anthropic, "", Some("k".into())).is_ok());
    }
}
