mod common;

use common::{Reply, assert_golden, ok, start};
use serde_json::json;
use std::sync::Arc;
use vf_core::{AppId, LlmRequest, Provider, ProviderId, ProviderKind, Style, TextGenerator};
use vf_llm::{Anthropic, CleanupCtx, CleanupRejected, LlmError, OpenAiCompatible};

fn req() -> LlmRequest {
    LlmRequest { system: "You clean up text.".into(), user: "hello world".into(), max_tokens: 300, timeout_ms: 5_000 }
}

fn chat_reply(text: &str) -> Reply {
    ok(json!({
        "id": "chatcmpl-1",
        "object": "chat.completion",
        "choices": [{ "index": 0, "message": { "role": "assistant", "content": text }, "finish_reason": "stop" }]
    }))
}

fn messages_reply(blocks: serde_json::Value, stop: &str) -> Reply {
    ok(json!({
        "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-haiku-5-5",
        "content": blocks, "stop_reason": stop,
        "usage": { "input_tokens": 10, "output_tokens": 3 }
    }))
}

fn provider(kind: ProviderKind, url: &str) -> Provider {
    Provider { id: ProviderId("mock".into()), kind, name: "Mock".into(), base_url: url.into(), default_model: None }
}

fn llm_error(e: &anyhow::Error) -> &LlmError {
    e.downcast_ref::<LlmError>().unwrap_or_else(|| panic!("not an LlmError: {e:#}"))
}

#[tokio::test]
async fn openai_request_golden_and_response() {
    let mock = start(|_| chat_reply("Hello, world.")).await;
    let llm = OpenAiCompatible::new(&mock.url, Some("sk-test".into()), "llama3.2");
    assert_eq!(llm.complete(req()).await.unwrap(), "Hello, world.");
    let r = &mock.requests()[0];
    assert_eq!((r.method.as_str(), r.path.as_str()), ("POST", "/v1/chat/completions"));
    assert_eq!(r.header("authorization"), Some("Bearer sk-test"));
    assert_eq!(r.header("content-type"), Some("application/json"));
    assert_golden("openai_chat", &r.json());
}

#[tokio::test]
async fn openai_without_key_sends_no_auth_and_strips_reasoning() {
    let mock = start(|_| chat_reply("<think>The user wants...</think>\n\nHello, world.")).await;
    let llm = OpenAiCompatible::new(&format!("{}/", mock.url), None, "qwen3:0.6b");
    assert_eq!(llm.complete(req()).await.unwrap(), "Hello, world.");
    let r = &mock.requests()[0];
    assert_eq!(r.path, "/v1/chat/completions");
    assert_eq!(r.header("authorization"), None);
}

#[tokio::test]
async fn openai_empty_content_is_an_error() {
    let mock = start(|_| chat_reply("")).await;
    let e = OpenAiCompatible::new(&mock.url, None, "m").complete(req()).await.unwrap_err();
    assert!(matches!(llm_error(&e), LlmError::BadResponse(_)));
}

#[tokio::test]
async fn anthropic_haiku_request_golden_and_text_blocks() {
    let mock = start(|_| {
        messages_reply(
            json!([
                { "type": "thinking", "thinking": "", "signature": "sig" },
                { "type": "text", "text": "Hello, " },
                { "type": "text", "text": "world." }
            ]),
            "end_turn",
        )
    })
    .await;
    let llm = Anthropic::new(&mock.url, "sk-ant-test".into(), "claude-haiku-5-5");
    assert_eq!(llm.complete(req()).await.unwrap(), "Hello, world.");
    let r = &mock.requests()[0];
    assert_eq!((r.method.as_str(), r.path.as_str()), ("POST", "/v1/messages"));
    assert_eq!(r.header("x-api-key"), Some("sk-ant-test"));
    assert_eq!(r.header("anthropic-version"), Some("2026-10-21"));
    assert_eq!(r.header("authorization"), None);
    assert_golden("anthropic_haiku", &r.json());
}

#[tokio::test]
async fn anthropic_sonnet_keeps_server_defaults() {
    let mock = start(|_| messages_reply(json!([{ "type": "text", "text": "ok" }]), "end_turn")).await;
    let llm = Anthropic::new(&mock.url, "k".into(), "claude-sonnet-5-5");
    llm.complete(req()).await.unwrap();
    let body = mock.requests()[0].json();
    assert_golden("anthropic_sonnet", &body);
    for banned in ["temperature", "top_p", "top_k", "thinking", "output_config"] {
        assert!(body.get(banned).is_none(), "{banned} sent");
    }
}

#[tokio::test]
async fn anthropic_refusal_is_typed() {
    let mock = start(|_| messages_reply(json!([]), "refusal")).await;
    let e = Anthropic::new(&mock.url, "k".into(), "claude-sonnet-5-5").complete(req()).await.unwrap_err();
    assert_eq!(llm_error(&e), &LlmError::Refusal);
}

#[tokio::test]
async fn http_errors_carry_status_and_provider_message() {
    let mock = start(|_| Reply {
        status: 401,
        body: json!({ "type": "error", "error": { "type": "authentication_error", "message": "invalid x-api-key" } })
            .to_string(),
        delay_ms: 0,
    })
    .await;
    let e = Anthropic::new(&mock.url, "bad".into(), "claude-haiku-5-5").complete(req()).await.unwrap_err();
    assert_eq!(llm_error(&e), &LlmError::Http { status: 401, message: "invalid x-api-key".into() });

    let mock = start(|_| Reply { status: 429, body: "slow down".into(), delay_ms: 0 }).await;
    let e = OpenAiCompatible::new(&mock.url, None, "m").complete(req()).await.unwrap_err();
    assert_eq!(llm_error(&e), &LlmError::Http { status: 429, message: "slow down".into() });
}

#[tokio::test]
async fn request_timeout_is_typed() {
    let mock = start(|_| Reply { delay_ms: 2_000, ..chat_reply("late") }).await;
    let mut r = req();
    r.timeout_ms = 150;
    let started = std::time::Instant::now();
    let e = OpenAiCompatible::new(&mock.url, None, "m").complete(r).await.unwrap_err();
    assert_eq!(llm_error(&e), &LlmError::Timeout);
    assert!(started.elapsed().as_millis() < 1_500);
}

#[tokio::test]
async fn connection_refused_is_a_network_error() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    drop(listener);
    let e = OpenAiCompatible::new(&url, None, "m").complete(req()).await.unwrap_err();
    assert!(matches!(llm_error(&e), LlmError::Network(_)));
}

#[tokio::test]
async fn list_models_openai_compatible() {
    let mock = start(|_| {
        ok(json!({ "object": "list", "data": [
            { "id": "qwen3:0.6b", "object": "model" },
            { "id": "llama3.2:1b", "object": "model" },
            { "id": "qwen3:0.6b", "object": "model" }
        ]}))
    })
    .await;
    let p = provider(ProviderKind::OpenAiCompatible, &mock.url);
    let models = vf_llm::list_models_with_key(&p, Some("k".into())).await.unwrap();
    assert_eq!(models, ["llama3.2:1b", "qwen3:0.6b"]);
    let r = &mock.requests()[0];
    assert_eq!((r.method.as_str(), r.path.as_str()), ("GET", "/v1/models"));
    assert_eq!(r.header("authorization"), Some("Bearer k"));
}

#[tokio::test]
async fn list_models_anthropic_paginates() {
    let mock = start(|r| {
        if r.path.contains("after_id=claude-sonnet-5-5") {
            ok(json!({ "data": [{ "id": "claude-haiku-5-5", "type": "model" }],
                       "has_more": false, "first_id": "claude-haiku-5-5", "last_id": "claude-haiku-5-5" }))
        } else {
            ok(json!({ "data": [{ "id": "claude-opus-5-5", "type": "model" }, { "id": "claude-sonnet-5-5", "type": "model" }],
                       "has_more": true, "first_id": "claude-opus-5-5", "last_id": "claude-sonnet-5-5" }))
        }
    })
    .await;
    let p = provider(ProviderKind::Anthropic, &mock.url);
    let models = vf_llm::list_models_with_key(&p, Some("sk-ant".into())).await.unwrap();
    assert_eq!(models, ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"]);
    let reqs = mock.requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].path, "/v1/models?limit=1000");
    assert_eq!(reqs[1].path, "/v1/models?limit=1000&after_id=claude-sonnet-5-5");
    assert!(reqs.iter().all(|r| r.header("x-api-key") == Some("sk-ant")));
    assert!(reqs.iter().all(|r| r.header("anthropic-version") == Some("2026-10-21")));
    assert!(vf_llm::list_models_with_key(&p, None).await.is_err());
}

fn cleanup_ctx() -> CleanupCtx {
    CleanupCtx {
        style: Style::Formal,
        app: Some(AppId("slack".into())),
        vocabulary: vec!["Kubernetes".into()],
        instruction: String::new(),
    }
}

#[tokio::test]
async fn cleanup_request_goldens_for_both_kinds() {
    let text = "um we deploy it on cooper net ease tomorrow";
    let mock = start(|r| {
        if r.path.ends_with("/messages") {
            messages_reply(json!([{ "type": "text", "text": "We deploy it on Kubernetes tomorrow." }]), "end_turn")
        } else {
            chat_reply("We deploy it on Kubernetes tomorrow.")
        }
    })
    .await;
    let oa = OpenAiCompatible::new(&mock.url, None, "llama3.2");
    let an = Anthropic::new(&mock.url, "k".into(), "claude-haiku-5-5");
    assert_eq!(vf_llm::cleanup(&oa, text, &cleanup_ctx()).await.unwrap(), "We deploy it on Kubernetes tomorrow.");
    assert_eq!(vf_llm::cleanup(&an, text, &cleanup_ctx()).await.unwrap(), "We deploy it on Kubernetes tomorrow.");
    let reqs = mock.requests();
    assert_golden("openai_cleanup", &reqs[0].json());
    assert_golden("anthropic_cleanup", &reqs[1].json());
}

#[tokio::test]
async fn cleanup_sends_the_filled_instruction_with_the_style() {
    let text = "um we deploy it on cooper net ease tomorrow";
    let mock = start(|r| {
        if r.path.ends_with("/messages") {
            messages_reply(json!([{ "type": "text", "text": "We deploy it on Kubernetes tomorrow." }]), "end_turn")
        } else {
            chat_reply("We deploy it on Kubernetes tomorrow.")
        }
    })
    .await;
    let ctx =
        CleanupCtx { instruction: "Slack tone for ${app}; terms: ${vocabulary}. ${output}".into(), ..cleanup_ctx() };
    let want = "Slack tone for slack; terms: Kubernetes. the transcript between <transcript> tags in the user message";
    let an = Anthropic::new(&mock.url, "k".into(), "claude-haiku-5-5");
    let oa = OpenAiCompatible::new(&mock.url, None, "llama3.2");
    assert_eq!(vf_llm::cleanup(&an, text, &ctx).await.unwrap(), "We deploy it on Kubernetes tomorrow.");
    assert_eq!(vf_llm::cleanup(&oa, text, &ctx).await.unwrap(), "We deploy it on Kubernetes tomorrow.");
    let reqs = mock.requests();
    let system = reqs[0].json()["system"].to_string();
    assert!(system.contains(want), "{system}");
    assert!(system.contains("Style: formal"), "{system}");
    let chat = reqs[1].json();
    assert!(chat["messages"][0]["content"].as_str().unwrap().contains(want));
    assert!(chat["messages"][1]["content"].as_str().unwrap().contains(text));
}

#[tokio::test]
async fn cleanup_rejects_an_answer_and_skips_empty_input() {
    let mock = start(|_| chat_reply("The capital of France is Paris.")).await;
    let llm = OpenAiCompatible::new(&mock.url, None, "m");
    let e = vf_llm::cleanup(&llm, "what is the capital of france", &CleanupCtx::default()).await.unwrap_err();
    let rejected = e.downcast_ref::<CleanupRejected>().expect("CleanupRejected");
    assert!(rejected.0.contains("paris"), "{rejected}");
    assert!(!vf_llm::log_reason(&e).contains("paris"), "the log never holds dictated text");
    assert_eq!(vf_llm::cleanup(&llm, "  ", &CleanupCtx::default()).await.unwrap(), "  ");
    assert_eq!(mock.requests().len(), 1);
}

#[tokio::test]
async fn probe_latency_measures_round_trip() {
    let mock = start(|_| Reply { delay_ms: 120, ..chat_reply("OK") }).await;
    let llm = OpenAiCompatible::new(&mock.url, None, "m");
    let ms = vf_llm::probe_latency(&llm).await.unwrap();
    assert!((120..2_000).contains(&ms), "{ms} ms");
    let body = mock.requests()[0].json();
    assert_eq!(body["max_tokens"], 256);
}

#[tokio::test]
async fn generator_reads_key_from_installed_store() {
    let store = Arc::new(vf_llm::secrets::MemoryStore::default());
    vf_llm::secrets::install(store);
    let mock = start(|_| messages_reply(json!([{ "type": "text", "text": "ok" }]), "end_turn")).await;
    let p = provider(ProviderKind::Anthropic, &mock.url);
    assert!(vf_llm::generator(&p, "claude-haiku-5-5").is_err());
    vf_llm::secrets::set(&p.id, " sk-ant-stored \n").unwrap();
    let llm = vf_llm::generator(&p, "claude-haiku-5-5").unwrap();
    assert_eq!(llm.complete(req()).await.unwrap(), "ok");
    assert_eq!(mock.requests()[0].header("x-api-key"), Some("sk-ant-stored"));
    vf_llm::secrets::delete(&p.id).unwrap();
    assert_eq!(vf_llm::secrets::get(&p.id).unwrap(), None);
}
