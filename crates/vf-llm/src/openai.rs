use crate::http::{self, LlmError};
use serde_json::{Value, json};
use vf_core::{LlmRequest, Result, TextGenerator};

/// Chat Completions client for any OpenAI-compatible endpoint (Groq, OpenRouter, OpenAI, Cerebras, Ollama, LM Studio).
pub struct OpenAiCompatible {
    client: reqwest::Client,
    base_url: String,
    api_key: Option<String>,
    model: String,
}

impl OpenAiCompatible {
    pub fn new(base_url: &str, api_key: Option<String>, model: &str) -> OpenAiCompatible {
        OpenAiCompatible {
            client: http::client(),
            base_url: base_url.trim_end_matches('/').to_owned(),
            api_key: api_key.filter(|k| !k.is_empty()),
            model: model.to_owned(),
        }
    }

    /// The JSON body `complete` posts to `{base_url}/chat/completions`.
    pub fn request_body(&self, req: &LlmRequest) -> Value {
        let mut messages = Vec::with_capacity(2);
        if !req.system.is_empty() {
            messages.push(json!({ "role": "system", "content": req.system }));
        }
        messages.push(json!({ "role": "user", "content": req.user }));
        let mut body = json!({ "model": self.model, "messages": messages, "stream": false });
        body[token_field(&self.base_url)] = json!(req.max_tokens);
        body
    }

    fn authed(&self, rb: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match &self.api_key {
            Some(key) => rb.bearer_auth(key),
            None => rb,
        }
    }

    pub(crate) async fn models(&self, timeout_ms: u64) -> Result<Vec<String>> {
        let rb = self.authed(self.client.get(http::join(&self.base_url, "models")));
        let v = http::send_json(rb, timeout_ms).await?;
        let data = v
            .get("data")
            .or_else(|| v.get("models"))
            .and_then(Value::as_array)
            .ok_or_else(|| LlmError::BadResponse("no `data` array in models response".into()))?;
        let mut ids: Vec<String> = data
            .iter()
            .filter_map(|m| m.get("id").or_else(|| m.get("name")).and_then(Value::as_str))
            .map(str::to_owned)
            .collect();
        ids.sort();
        ids.dedup();
        Ok(ids)
    }
}

/// OpenAI's reasoning models reject `max_tokens`; the hosts that document `max_completion_tokens` get it.
fn token_field(base_url: &str) -> &'static str {
    let host = base_url.split("://").nth(1).unwrap_or(base_url).split(['/', ':']).next().unwrap_or("");
    match host {
        "api.openai.com" | "api.groq.com" | "api.cerebras.ai" => "max_completion_tokens",
        _ => "max_tokens",
    }
}

#[async_trait::async_trait]
impl TextGenerator for OpenAiCompatible {
    async fn complete(&self, req: LlmRequest) -> Result<String> {
        let body = self.request_body(&req);
        let rb = self.authed(self.client.post(http::join(&self.base_url, "chat/completions"))).json(&body);
        let v = http::send_json(rb, req.timeout_ms).await?;
        let choice = v.pointer("/choices/0").ok_or_else(|| LlmError::BadResponse("no choices".into()))?;
        if choice.get("finish_reason").and_then(Value::as_str) == Some("length") {
            log::warn!(target: "llm", "{}: completion hit max_tokens ({})", self.model, req.max_tokens);
        }
        let content = choice.pointer("/message/content").and_then(Value::as_str).unwrap_or_default();
        let text = crate::text::strip_reasoning(content);
        if text.is_empty() {
            return Err(LlmError::BadResponse("empty completion".into()).into());
        }
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::token_field;

    #[test]
    fn token_field_per_host() {
        assert_eq!(token_field("https://api.openai.com/v1"), "max_completion_tokens");
        assert_eq!(token_field("https://api.groq.com/openai/v1"), "max_completion_tokens");
        assert_eq!(token_field("https://api.cerebras.ai/v1"), "max_completion_tokens");
        assert_eq!(token_field("http://localhost:11434/v1"), "max_tokens");
        assert_eq!(token_field("https://openrouter.ai/api/v1"), "max_tokens");
    }
}
