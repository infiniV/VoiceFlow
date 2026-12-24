use crate::http::{self, LlmError};
use serde_json::{Value, json};
use vf_core::{LlmRequest, Result, TextGenerator};

/// `anthropic-version` header, from the claude-api skill (raw HTTP, 2026-10-21). This version rejects
/// `temperature`, `top_p` and `top_k`, so they are never sent.
pub const ANTHROPIC_VERSION: &str = "2026-10-21";

/// Messages API client (`POST {base_url}/messages`).
pub struct Anthropic {
    client: reqwest::Client,
    base_url: String,
    api_key: String,
    model: String,
}

impl Anthropic {
    pub fn new(base_url: &str, api_key: String, model: &str) -> Anthropic {
        Anthropic {
            client: http::client(),
            base_url: base_url.trim_end_matches('/').to_owned(),
            api_key,
            model: model.to_owned(),
        }
    }

    /// The JSON body `complete` posts. Haiku 5+ runs with effort `low` and thinking disabled (research 07 §4);
    /// every other model keeps its server defaults, which also keeps older models free of unsupported fields.
    pub fn request_body(&self, req: &LlmRequest) -> Value {
        let mut body = json!({
            "model": self.model,
            "max_tokens": req.max_tokens,
            "messages": [{ "role": "user", "content": req.user }],
        });
        if !req.system.is_empty() {
            body["system"] = json!(req.system);
        }
        if is_haiku_5_or_later(&self.model) {
            body["thinking"] = json!({ "type": "disabled" });
            body["output_config"] = json!({ "effort": "low" });
        }
        body
    }

    fn headers(&self, rb: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        rb.header("x-api-key", &self.api_key).header("anthropic-version", ANTHROPIC_VERSION)
    }

    pub(crate) async fn models(&self, timeout_ms: u64) -> Result<Vec<String>> {
        let mut ids = Vec::new();
        let mut after: Option<String> = None;
        loop {
            let mut url = reqwest::Url::parse(&http::join(&self.base_url, "models"))
                .map_err(|e| LlmError::BadResponse(format!("bad base URL: {e}")))?;
            url.query_pairs_mut().append_pair("limit", "1000");
            if let Some(a) = &after {
                url.query_pairs_mut().append_pair("after_id", a);
            }
            let rb = self.headers(self.client.get(url));
            let v = http::send_json(rb, timeout_ms).await?;
            let data = v
                .get("data")
                .and_then(Value::as_array)
                .ok_or_else(|| LlmError::BadResponse("no `data` array in models response".into()))?;
            ids.extend(data.iter().filter_map(|m| m.get("id").and_then(Value::as_str)).map(str::to_owned));
            let last = v.get("last_id").and_then(Value::as_str).map(str::to_owned);
            match (v.get("has_more").and_then(Value::as_bool), last) {
                (Some(true), Some(last)) if after.as_deref() != Some(last.as_str()) => after = Some(last),
                _ => break,
            }
        }
        Ok(ids)
    }
}

fn is_haiku_5_or_later(model: &str) -> bool {
    model
        .strip_prefix("claude-haiku-")
        .and_then(|rest| rest.split('-').next())
        .and_then(|major| major.parse::<u32>().ok())
        .is_some_and(|major| major >= 5)
}

#[async_trait::async_trait]
impl TextGenerator for Anthropic {
    async fn complete(&self, req: LlmRequest) -> Result<String> {
        let body = self.request_body(&req);
        let rb = self.headers(self.client.post(http::join(&self.base_url, "messages"))).json(&body);
        let v = http::send_json(rb, req.timeout_ms).await?;
        match v.get("stop_reason").and_then(Value::as_str) {
            Some("refusal") => return Err(LlmError::Refusal.into()),
            Some("max_tokens") => {
                log::warn!(target: "llm", "{}: response hit max_tokens ({})", self.model, req.max_tokens)
            }
            _ => {}
        }
        let blocks =
            v.get("content").and_then(Value::as_array).ok_or_else(|| LlmError::BadResponse("no content".into()))?;
        let text: String = blocks
            .iter()
            .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|b| b.get("text").and_then(Value::as_str))
            .collect();
        let text = text.trim();
        if text.is_empty() {
            return Err(LlmError::BadResponse("no text in response".into()).into());
        }
        Ok(text.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::is_haiku_5_or_later;

    #[test]
    fn haiku_detection() {
        assert!(is_haiku_5_or_later("claude-haiku-5-5"));
        assert!(is_haiku_5_or_later("claude-haiku-6"));
        assert!(!is_haiku_5_or_later("claude-haiku-4-5"));
        assert!(!is_haiku_5_or_later("claude-sonnet-5-5"));
        assert!(!is_haiku_5_or_later("claude-3-5-haiku-latest"));
    }
}
