use crate::words;
use std::collections::HashMap;
use vf_core::{AppId, EntryStatus, MatchMode, ReplacementRule, RulePhase};

struct Pat<'r> {
    rule: &'r ReplacementRule,
    words: Vec<String>,
    gaps: Vec<String>,
    letters: String,
}

/// Applies active rules for `app` that run in `pass` (`PostStt` or `PostLlm`). Returns the text and the ids
/// of the rules that hit.
///
/// One left-to-right scan: at each word the highest-precedence matching rule wins (priority, then Exact, then
/// WordCi, then longer patterns, then newer ids) and the scan resumes after the replaced span, so replacements never
/// chain.
pub fn apply(text: &str, rules: &[ReplacementRule], app: Option<&AppId>, pass: RulePhase) -> (String, Vec<i64>) {
    let mut pats: Vec<Pat> = rules
        .iter()
        .filter(|r| r.status == EntryStatus::Active && r.phase.runs_in(pass))
        .filter(|r| r.apps.is_empty() || app.is_some_and(|a| r.apps.contains(a)))
        .filter_map(compile)
        .collect();
    if pats.is_empty() {
        return (text.to_string(), Vec::new());
    }
    pats.sort_by_key(|p| {
        let rank = match p.rule.mode {
            MatchMode::Exact => 0,
            MatchMode::WordCi => 1,
        };
        (
            std::cmp::Reverse(p.rule.priority),
            rank,
            std::cmp::Reverse(p.words.len()),
            std::cmp::Reverse(p.letters.len()),
            std::cmp::Reverse(p.rule.id),
        )
    });

    let mut by_lower: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut by_exact: HashMap<&str, Vec<usize>> = HashMap::new();
    for (idx, p) in pats.iter().enumerate() {
        match p.rule.mode {
            MatchMode::Exact => by_exact.entry(p.words[0].as_str()).or_default().push(idx),
            MatchMode::WordCi => by_lower.entry(p.words[0].as_str()).or_default().push(idx),
        }
    }

    let spans = words::spans(text);
    let lower: Vec<String> = spans.iter().map(|&(s, e)| text[s..e].to_lowercase()).collect();
    let mut out = String::with_capacity(text.len() + 16);
    let mut hits: Vec<i64> = Vec::new();
    let mut last = 0;
    let mut i = 0;
    while i < spans.len() {
        let mut best: Option<(usize, usize)> = None;
        if let Some(list) = by_lower.get(lower[i].as_str())
            && let Some((idx, n)) =
                list.iter().find_map(|&idx| words_match(text, &spans, &lower, i, &pats[idx], true).map(|n| (idx, n)))
        {
            consider(idx, n, &mut best);
        }
        let (s, e) = spans[i];
        if let Some(list) = by_exact.get(&text[s..e])
            && let Some((idx, n)) =
                list.iter().find_map(|&idx| words_match(text, &spans, &lower, i, &pats[idx], false).map(|n| (idx, n)))
        {
            consider(idx, n, &mut best);
        }

        match best {
            Some((idx, n)) => {
                let (start, end) = (spans[i].0, spans[i + n - 1].1);
                let rule = pats[idx].rule;
                let replacement = adapt_case(&rule.replace, &text[start..end]);
                if replacement != text[start..end] {
                    out.push_str(&text[last..start]);
                    out.push_str(&replacement);
                    last = end;
                    if !hits.contains(&rule.id) {
                        hits.push(rule.id);
                    }
                }
                i += n;
            }
            None => i += 1,
        }
    }
    out.push_str(&text[last..]);
    (out, hits)
}

fn consider(idx: usize, n: usize, best: &mut Option<(usize, usize)>) {
    if best.is_none_or(|(b, _)| idx < b) {
        *best = Some((idx, n));
    }
}

fn compile(rule: &ReplacementRule) -> Option<Pat<'_>> {
    let spans = words::spans(&rule.pattern);
    if spans.is_empty() {
        return None;
    }
    let exact = rule.mode == MatchMode::Exact;
    let words: Vec<String> = spans
        .iter()
        .map(|&(s, e)| if exact { rule.pattern[s..e].to_string() } else { rule.pattern[s..e].to_lowercase() })
        .collect();
    let gaps = spans.windows(2).map(|w| rule.pattern[w[0].1..w[1].0].to_string()).collect();
    let letters = words::letters(&rule.pattern);
    Some(Pat { rule, words, gaps, letters })
}

fn gap_ok(text_gap: &str, pat_gap: &str) -> bool {
    if pat_gap.chars().all(char::is_whitespace) {
        !text_gap.is_empty() && text_gap.chars().all(char::is_whitespace)
    } else {
        text_gap == pat_gap
    }
}

fn words_match(text: &str, spans: &[(usize, usize)], lower: &[String], i: usize, p: &Pat, ci: bool) -> Option<usize> {
    let n = p.words.len();
    if i + n > spans.len() {
        return None;
    }
    for (k, w) in p.words.iter().enumerate() {
        let (s, e) = spans[i + k];
        let word = if ci { lower[i + k].as_str() } else { &text[s..e] };
        if word != w {
            return None;
        }
        if k > 0 && !gap_ok(&text[spans[i + k - 1].1..s], &p.gaps[k - 1]) {
            return None;
        }
    }
    Some(n)
}

fn adapt_case(replace: &str, matched: &str) -> String {
    let starts_upper = matched.chars().next().is_some_and(char::is_uppercase);
    if starts_upper && !replace.chars().any(char::is_uppercase) {
        let mut chars = replace.chars();
        if let Some(c) = chars.next() {
            return c.to_uppercase().chain(chars).collect();
        }
    }
    replace.to_string()
}
