use serde_json::Value;
use std::time::Duration;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const ERROR_BODY_CHARS: usize = 300;

/// A failed provider call. Wrapped in `anyhow::Error`; downcast to tell auth, rate-limit and network errors apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LlmError {
    /// Non-2xx response. `message` is the provider's error message, never the request.
    Http {
        status: u16,
        message: String,
    },
    Timeout,
    Network(String),
    /// The provider declined to answer (Anthropic `stop_reason: "refusal"`).
    Refusal,
    /// 2xx with no text, or a body that does not match the API shape.
    BadResponse(String),
}

impl std::fmt::Display for LlmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LlmError::Http { status, message } => write!(f, "HTTP {status}: {message}"),
            LlmError::Timeout => f.write_str("request timed out"),
            LlmError::Network(e) => write!(f, "network error: {e}"),
            LlmError::Refusal => f.write_str("the model declined the request"),
            LlmError::BadResponse(e) => write!(f, "unexpected response: {e}"),
        }
    }
}

impl std::error::Error for LlmError {}

pub(crate) fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .user_agent(concat!("VoiceFlow/", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_default()
}

pub(crate) fn join(base_url: &str, path: &str) -> String {
    format!("{}/{}", base_url.trim_end_matches('/'), path.trim_start_matches('/'))
}

pub(crate) async fn send_json(req: reqwest::RequestBuilder, timeout_ms: u64) -> Result<Value, LlmError> {
    let resp = req.timeout(Duration::from_millis(timeout_ms.max(1))).send().await.map_err(map_reqwest)?;
    let status = resp.status();
    let body = resp.text().await.map_err(map_reqwest)?;
    if !status.is_success() {
        return Err(LlmError::Http { status: status.as_u16(), message: error_message(&body) });
    }
    serde_json::from_str(&body).map_err(|e| LlmError::BadResponse(format!("invalid JSON: {e}")))
}

fn map_reqwest(e: reqwest::Error) -> LlmError {
    if e.is_timeout() { LlmError::Timeout } else { LlmError::Network(e.without_url().to_string()) }
}

fn error_message(body: &str) -> String {
    let parsed: Option<Value> = serde_json::from_str(body).ok();
    let msg = parsed
        .as_ref()
        .and_then(|v| {
            v.pointer("/error/message")
                .or_else(|| v.get("error").filter(|e| e.is_string()))
                .or_else(|| v.get("message"))
        })
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| body.trim().to_owned());
    truncate(&msg, ERROR_BODY_CHARS)
}

fn truncate(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_owned(),
    }
}
