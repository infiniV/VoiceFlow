mod common;

use common::{ok, start};
use serde_json::json;
use std::sync::Mutex;
use vf_core::{LlmRequest, TextGenerator};
use vf_llm::{CHUNK_TOKENS, DEFAULT_SUMMARY_PROMPT, OpenAiCompatible, estimate_tokens};

struct Fake {
    calls: Mutex<Vec<LlmRequest>>,
    reply: Box<dyn Fn(&LlmRequest) -> String + Send + Sync>,
}

impl Fake {
    fn new(reply: impl Fn(&LlmRequest) -> String + Send + Sync + 'static) -> Fake {
        Fake { calls: Mutex::new(Vec::new()), reply: Box::new(reply) }
    }

    fn calls(&self) -> Vec<LlmRequest> {
        self.calls.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl TextGenerator for Fake {
    async fn complete(&self, req: LlmRequest) -> vf_core::Result<String> {
        let out = (self.reply)(&req);
        self.calls.lock().unwrap().push(req);
        Ok(out)
    }
}

fn transcript(lines: usize) -> String {
    (0..lines)
        .map(|i| format!("[{i:05}] Speaker {}: we talked about item {i} and agreed on next steps.\n", i % 3))
        .collect()
}

#[tokio::test]
async fn short_transcript_is_one_call_with_default_prompt() {
    let llm = Fake::new(|_| "## TL;DR\nShort.".into());
    let out = vf_llm::summarize(&llm, "Alice: ship it Friday.\nBob: agreed.", None).await.unwrap();
    assert_eq!(out, "## TL;DR\nShort.");
    let calls = llm.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].system, DEFAULT_SUMMARY_PROMPT);
    assert_eq!(calls[0].user, "Transcript:\nAlice: ship it Friday.\nBob: agreed.");
}

#[tokio::test]
async fn custom_prompt_is_used_and_empty_transcript_fails() {
    let llm = Fake::new(|_| "x".into());
    vf_llm::summarize(&llm, "hello", Some("Bullet points only")).await.unwrap();
    assert_eq!(llm.calls()[0].system, "Bullet points only");
    assert!(vf_llm::summarize(&llm, "  \n", None).await.is_err());
}

#[tokio::test]
async fn long_transcript_maps_each_chunk_then_reduces() {
    let text = transcript(400);
    let llm = Fake::new(|r| {
        if r.system.contains("condensing part") { format!("- notes ({} chars)", r.user.len()) } else { "FINAL".into() }
    });
    let out = vf_llm::summarize_chunked(&llm, &text, None, 1_000).await.unwrap();
    assert_eq!(out, "FINAL");
    let calls = llm.calls();
    let (maps, reduce) = calls.split_at(calls.len() - 1);
    let n = maps.len();
    assert!(n >= 2, "expected several chunks, got {n}");
    for (i, m) in maps.iter().enumerate() {
        assert!(m.system.contains(&format!("part {} of {n}", i + 1)), "{}", m.system);
        assert!(estimate_tokens(&m.user) <= 1_000);
    }
    let mapped: String = maps.iter().map(|m| m.user.as_str()).collect::<Vec<_>>().join("\n");
    assert_eq!(mapped.lines().count(), 400, "every transcript line goes to exactly one chunk");
    assert_eq!(reduce[0].system, DEFAULT_SUMMARY_PROMPT);
    assert!(reduce[0].user.contains("## Part 1\n- notes"));
    assert!(reduce[0].user.contains(&format!("## Part {n}\n")));
}

#[tokio::test]
async fn oversized_notes_are_reduced_again_and_rounds_are_bounded() {
    let text = transcript(400);
    let llm = Fake::new(|r| if r.system.contains("condensing part") { "word ".repeat(900) } else { "FINAL".into() });
    assert_eq!(vf_llm::summarize_chunked(&llm, &text, None, 1_000).await.unwrap(), "FINAL");
    let calls = llm.calls();
    assert!(calls.iter().any(|c| c.system.contains("notes condensed from a meeting transcript")));
    assert!(calls.len() < 400, "{} calls", calls.len());
    assert!(calls.last().unwrap().user.matches("## Part").count() > 1);
}

#[tokio::test]
async fn default_chunks_are_12k_tokens_over_http() {
    let text = transcript(2_500);
    assert!(estimate_tokens(&text) > 2 * CHUNK_TOKENS);
    let mock = start(|r| {
        let body: serde_json::Value = serde_json::from_str(&r.body).unwrap();
        let system = body["messages"][0]["content"].as_str().unwrap_or("").to_owned();
        let text = if system.contains("condensing part") { "- a note" } else { "## TL;DR\nDone." };
        ok(json!({ "choices": [{ "message": { "role": "assistant", "content": text }, "finish_reason": "stop" }] }))
    })
    .await;
    let llm = OpenAiCompatible::new(&mock.url, None, "m");
    assert_eq!(vf_llm::summarize(&llm, &text, None).await.unwrap(), "## TL;DR\nDone.");
    let reqs = mock.requests();
    let expected_chunks = text.chars().count().div_ceil(CHUNK_TOKENS * 4);
    assert!(reqs.len() == expected_chunks + 1 || reqs.len() == expected_chunks + 2, "{} requests", reqs.len());
    for r in &reqs[..reqs.len() - 1] {
        let user = r.json()["messages"][1]["content"].as_str().unwrap().to_owned();
        assert!(estimate_tokens(&user) <= CHUNK_TOKENS);
    }
}

#[tokio::test]
async fn title_is_cleaned_and_uses_the_transcript_head() {
    let llm = Fake::new(|_| "Title: \"Q3 budget review.\"".into());
    let long = "budget ".repeat(5_000);
    assert_eq!(vf_llm::title(&llm, &long).await.unwrap(), "Q3 budget review");
    let call = &llm.calls()[0];
    assert!(call.user.chars().count() <= 4_000 + "Transcript:\n".len());
    let empty = Fake::new(|_| "\"\"".into());
    assert!(vf_llm::title(&empty, "some talk").await.is_err());
}
