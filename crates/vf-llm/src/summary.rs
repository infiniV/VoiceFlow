use crate::text::chunk_text;
use anyhow::Context;
use vf_core::{LlmRequest, Result, TextGenerator};

/// Chunk size for the map step, in estimated tokens.
pub const CHUNK_TOKENS: usize = 12_000;
const MAX_ROUNDS: usize = 3;
const MAP_MAX_TOKENS: u32 = 4096;
const REDUCE_MAX_TOKENS: u32 = 8192;
const SUMMARY_TIMEOUT_MS: u64 = 180_000;
const TITLE_TIMEOUT_MS: u64 = 30_000;
const TITLE_INPUT_CHARS: usize = 4_000;
const TITLE_MAX_CHARS: usize = 80;

/// v1's `DEFAULT_LLM_PROMPT`, without its `{transcript}` placeholder.
pub const DEFAULT_SUMMARY_PROMPT: &str = "You are a meeting-notes assistant. Read the transcript and produce a \
structured summary in Markdown with these sections, in this order:

## TL;DR
One or two sentences.

## Key topics
Bulleted list.

## Decisions
Bulleted list.

## Action items
Bulleted list. When an owner is mentioned, prefix with [Owner].

## Open questions
Bulleted list. Omit the section if none.";

const SUMMARY_SYSTEM: &str = "You write meeting summaries. Use only facts stated in the transcript.";

const NOTES_PREAMBLE: &str = "The transcript was too long for one pass, so it was condensed into notes from \
consecutive parts of one meeting, in order. Treat these notes as the transcript.\n\n";

const TITLE_SYSTEM: &str = "You are naming a meeting recording. Read the transcript and produce a short, specific \
title that captures what the meeting was about. Hard rules:
- 3 to 7 words
- No surrounding quotes
- No trailing punctuation
- No prefixes like 'Title:' or 'Meeting about'
- Plain English, sentence case
Return only the title text, nothing else.";

fn map_system(part: usize, parts: usize, notes: bool) -> String {
    let what = if notes { "notes condensed from a meeting transcript" } else { "a meeting transcript" };
    format!(
        "You are condensing part {part} of {parts} of {what}. Write a tight bulleted list of the topics, decisions, \
         action items (with owners when named) and open questions in this part only. Keep names, numbers and dates \
         exactly. Do not write a full summary; that comes later."
    )
}

/// The final request. A `{transcript}` placeholder in `prompt` (v1 templates) is filled in place; otherwise the
/// prompt is the system message and the transcript is the user message.
fn reduce_request(prompt: &str, body: &str, notes: bool) -> LlmRequest {
    let preamble = if notes { NOTES_PREAMBLE } else { "" };
    let (system, user) = if prompt.contains("{transcript}") {
        (SUMMARY_SYSTEM.to_owned(), format!("{preamble}{}", prompt.replace("{transcript}", body)))
    } else {
        (prompt.to_owned(), format!("{preamble}Transcript:\n{body}"))
    };
    LlmRequest { system, user, max_tokens: REDUCE_MAX_TOKENS, timeout_ms: SUMMARY_TIMEOUT_MS }
}

/// `summarize` with a chunk size, for tests and callers that know their model's context.
pub async fn summarize_chunked(
    llm: &dyn TextGenerator,
    transcript: &str,
    prompt: Option<&str>,
    chunk_tokens: usize,
) -> Result<String> {
    let transcript = transcript.trim();
    anyhow::ensure!(!transcript.is_empty(), "empty transcript");
    let prompt = prompt.map(str::trim).filter(|p| !p.is_empty()).unwrap_or(DEFAULT_SUMMARY_PROMPT);
    let mut body = transcript.to_owned();
    let mut notes = false;
    for _ in 0..MAX_ROUNDS {
        let chunks = chunk_text(&body, chunk_tokens);
        if chunks.len() <= 1 {
            break;
        }
        let parts = chunks.len();
        let mut out = Vec::with_capacity(parts);
        for (i, chunk) in chunks.into_iter().enumerate() {
            let req = LlmRequest {
                system: map_system(i + 1, parts, notes),
                user: chunk,
                max_tokens: MAP_MAX_TOKENS,
                timeout_ms: SUMMARY_TIMEOUT_MS,
            };
            let part = llm.complete(req).await.with_context(|| format!("summarizing part {} of {parts}", i + 1))?;
            out.push(format!("## Part {}\n{}", i + 1, part.trim()));
        }
        body = out.join("\n\n");
        notes = true;
    }
    let summary = llm.complete(reduce_request(prompt, &body, notes)).await.context("writing the summary")?;
    Ok(summary.trim().to_owned())
}

pub(crate) async fn title(llm: &dyn TextGenerator, transcript: &str) -> Result<String> {
    let transcript = transcript.trim();
    anyhow::ensure!(!transcript.is_empty(), "empty transcript");
    let head = match transcript.char_indices().nth(TITLE_INPUT_CHARS) {
        Some((i, _)) => transcript[..i].rsplit_once(char::is_whitespace).map_or(&transcript[..i], |(h, _)| h),
        None => transcript,
    };
    let req = LlmRequest {
        system: TITLE_SYSTEM.to_owned(),
        user: format!("Transcript:\n{head}"),
        max_tokens: 1024,
        timeout_ms: TITLE_TIMEOUT_MS,
    };
    let raw = llm.complete(req).await?;
    let t = clean_title(&raw);
    anyhow::ensure!(!t.is_empty(), "the model returned no title");
    Ok(t)
}

pub(crate) fn clean_title(raw: &str) -> String {
    let line = raw.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let mut t = line.trim_start_matches(['#', '*', '-', ' ']).trim_end_matches(['*', ' ']);
    if let Some(rest) = t.get(..6).filter(|p| p.eq_ignore_ascii_case("title:")).map(|_| &t[6..]) {
        t = rest.trim();
    }
    let t = t.trim_matches(['"', '\'', '`', '\u{201c}', '\u{201d}', '*', ' ']);
    let t = t.trim_end_matches(['.', '!', '?', ':', ';', ',', ' ']);
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() <= TITLE_MAX_CHARS {
        return t;
    }
    let cut: String = t.chars().take(TITLE_MAX_CHARS).collect();
    cut.rsplit_once(' ').map_or(cut.clone(), |(h, _)| h.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_title_strips_decoration() {
        assert_eq!(clean_title("Title: \"Q3 roadmap review.\"\nextra"), "Q3 roadmap review");
        assert_eq!(clean_title("## **Hiring plan for Berlin**"), "Hiring plan for Berlin");
        assert_eq!(clean_title("\n\n  Budget   sync  \n"), "Budget sync");
        let long = "word ".repeat(40);
        assert!(clean_title(&long).chars().count() <= TITLE_MAX_CHARS);
    }

    #[test]
    fn reduce_request_fills_v1_placeholder() {
        let r = reduce_request("Summarize:\n{transcript}\nEnd", "hello", false);
        assert_eq!(r.system, SUMMARY_SYSTEM);
        assert_eq!(r.user, "Summarize:\nhello\nEnd");
        let r = reduce_request("Bullet points", "hello", true);
        assert_eq!(r.system, "Bullet points");
        assert!(r.user.starts_with(NOTES_PREAMBLE));
        assert!(r.user.ends_with("Transcript:\nhello"));
    }
}
