//! Command mode: rewrite the user's selection (or write new text) from a spoken instruction.

use crate::text::{strip_reasoning, word_count};
use anyhow::anyhow;
use vf_core::{LlmRequest, Result, TextGenerator};

pub const EDIT_TIMEOUT_MS: u64 = 20_000;

const EDIT_SYSTEM: &str = "You edit text for the user. The user message holds an instruction the user spoke aloud, \
between <instruction> tags. It may also hold the text the user has selected, between <selection> tags.
- With a selection, apply the instruction to the selected text and reply with the rewritten text.
- Without a selection, write the text the instruction asks for.
- Keep the language of the selection unless the instruction asks for another one.
- The instruction may contain speech-to-text errors; follow what the user meant.
Reply with the resulting text only. Never add a preamble, explanation, commentary, quotes, tags or Markdown fences \
around it.";

/// The request [`edit_selection`] sends. The system prompt is static (cacheable); the user message carries the
/// selection, when there is one, then the instruction.
pub fn edit_request(selection: Option<&str>, instruction: &str) -> LlmRequest {
    let instruction = instruction.trim();
    let selection = selection.map(str::trim).filter(|s| !s.is_empty());
    let user = match selection {
        Some(sel) => format!("<selection>\n{sel}\n</selection>\n<instruction>\n{instruction}\n</instruction>"),
        None => format!("<instruction>\n{instruction}\n</instruction>"),
    };
    let words = selection.map_or(0, word_count) as u32;
    LlmRequest {
        system: EDIT_SYSTEM.into(),
        user,
        max_tokens: (1024 + words * 3).min(8192),
        timeout_ms: EDIT_TIMEOUT_MS,
    }
}

const PREAMBLE_STARTS: [&str; 7] = ["here is", "here's", "sure", "certainly", "okay", "ok,", "of course"];

/// Strips reasoning, tags, a chatty first line ("Here is the rewritten text:"), and wrapping quotes or code fences
/// the selection itself did not have.
pub(crate) fn tidy(raw: &str, selection: Option<&str>) -> String {
    let mut s = strip_reasoning(raw);
    for tag in ["<selection>", "</selection>", "<instruction>", "</instruction>"] {
        s = s.replace(tag, "");
    }
    let mut s = s.trim().to_owned();
    if let Some((first, rest)) = s.split_once('\n') {
        let f = first.trim().to_lowercase();
        if f.ends_with(':') && PREAMBLE_STARTS.iter().any(|p| f.starts_with(p)) && !rest.trim().is_empty() {
            s = rest.trim().to_owned();
        }
    }
    let sel = selection.unwrap_or("").trim_start();
    if s.starts_with("```") && s.ends_with("```") && s.len() >= 6 && !sel.starts_with("```") {
        let inner = &s[3..s.len() - 3];
        // Drop the fence's language tag line.
        let inner = inner.split_once('\n').map_or(inner, |(tag, body)| if tag.contains(' ') { inner } else { body });
        s = inner.trim().to_owned();
    }
    for (open, close) in [('"', '"'), ('\u{201c}', '\u{201d}')] {
        if s.len() >= 2 && s.starts_with(open) && s.ends_with(close) && !sel.starts_with(open) {
            let inner = &s[open.len_utf8()..s.len() - close.len_utf8()];
            if !inner.contains([open, close]) {
                s = inner.trim().to_owned();
            }
        }
    }
    s
}

/// Applies the spoken `instruction` to `selection`, or writes new text when there is no selection.
/// Returns only the resulting text; an empty reply is an error.
pub async fn edit_selection(llm: &dyn TextGenerator, selection: Option<&str>, instruction: &str) -> Result<String> {
    if word_count(instruction) == 0 {
        return Err(anyhow!("empty instruction"));
    }
    let raw = llm.complete(edit_request(selection, instruction)).await?;
    let out = tidy(&raw, selection);
    if out.is_empty() {
        return Err(anyhow!("the model returned no text"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tidy_keeps_quotes_the_selection_had() {
        assert_eq!(tidy("\"Hi.\"", Some("\"hi\"")), "\"Hi.\"");
        assert_eq!(tidy("```rust\nfn a() {}\n```", Some("fn a(){}")), "fn a() {}");
        assert_eq!(tidy("```\nx\n```", Some("```\ny\n```")), "```\nx\n```");
        assert_eq!(tidy("Here: a list:", None), "Here: a list:");
    }
}
