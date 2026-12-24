use crate::words;
use std::collections::HashMap;
use vf_core::{AppId, EntryStatus, MatchMode, ReplacementRule, RulePhase};

const FUZZY_MIN_LETTERS: usize = 4;

struct Pat<'r> {
    rule: &'r ReplacementRule,
    words: Vec<String>,
    gaps: Vec<String>,
    letters: Vec<u8>,
    phonetic: PhoneticHash,
    mask: u64,
}

struct Window {
    letters: Vec<u8>,
    phonetic: PhoneticHash,
    mask: u64,
}

#[derive(Default, PartialEq)]
struct PhoneticHash {
    hash: u64,
    len: usize,
}

impl PhoneticHash {
    fn new(key: &str) -> PhoneticHash {
        let hash = key.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3));
        PhoneticHash { hash, len: key.len() }
    }
}

/// Applies active rules for `app` that run in `pass` (`PostStt` or `PostLlm`). Returns the text and the ids
/// of the rules that hit.
///
/// One left-to-right scan: at each word the highest-precedence matching rule wins (priority, then Exact, WordCi,
/// Fuzzy, then longer patterns, then newer ids) and the scan resumes after the replaced span, so replacements never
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
            MatchMode::Fuzzy => 2,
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
    let mut fuzzy: Vec<usize> = Vec::new();
    let mut max_window = 0;
    for (idx, p) in pats.iter().enumerate() {
        match p.rule.mode {
            MatchMode::Exact => by_exact.entry(p.words[0].as_str()).or_default().push(idx),
            MatchMode::WordCi => by_lower.entry(p.words[0].as_str()).or_default().push(idx),
            MatchMode::Fuzzy => {
                by_lower.entry(p.words[0].as_str()).or_default().push(idx);
                if p.letters.len() >= FUZZY_MIN_LETTERS {
                    fuzzy.push(idx);
                    max_window = max_window.max(p.words.len() + 1);
                }
            }
        }
    }

    let spans = words::spans(text);
    let lower: Vec<String> = spans.iter().map(|&(s, e)| text[s..e].to_lowercase()).collect();
    let mut out = String::with_capacity(text.len() + 16);
    let mut hits: Vec<i64> = Vec::new();
    let mut last = 0;
    let mut windows: Vec<Window> = Vec::with_capacity(max_window);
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
        if !fuzzy.is_empty() {
            fill_windows(text, &spans, &lower, i, max_window, &mut windows);
            for &idx in &fuzzy {
                if best.is_some_and(|(b, _)| b < idx) {
                    break;
                }
                let p = &pats[idx];
                let lo = p.words.len().saturating_sub(1).max(1);
                let hi = (p.words.len() + 1).min(windows.len());
                if let Some(n) = (lo..=hi).find(|&n| fuzzy_hit(&windows[n - 1], p)) {
                    consider(idx, n, &mut best);
                    break;
                }
            }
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
    let phonetic = if rule.mode == MatchMode::Fuzzy {
        PhoneticHash::new(&words::phonetic(&letters))
    } else {
        PhoneticHash::default()
    };
    let mask = words::letter_mask(letters.as_bytes());
    Some(Pat { rule, words, gaps, letters: letters.into_bytes(), phonetic, mask })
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

fn fill_windows(
    text: &str,
    spans: &[(usize, usize)],
    lower: &[String],
    i: usize,
    max: usize,
    windows: &mut Vec<Window>,
) {
    windows.clear();
    let mut acc = String::new();
    for k in 0..max {
        let j = i + k;
        if j >= spans.len() || (k > 0 && !gap_ok(&text[spans[j - 1].1..spans[j].0], " ")) {
            break;
        }
        acc.extend(lower[j].chars().filter(|c| c.is_alphanumeric()));
        windows.push(Window {
            letters: acc.clone().into_bytes(),
            phonetic: PhoneticHash::new(&words::phonetic(&acc)),
            mask: words::letter_mask(acc.as_bytes()),
        });
    }
}

/// Within 18% edits, or the same sound-alike key and within 50% edits. Each edit flips at most two letters in the
/// presence mask, which rejects most pairs before the distance is computed.
fn fuzzy_hit(w: &Window, p: &Pat) -> bool {
    let longest = w.letters.len().max(p.letters.len());
    let diff = w.letters.len().abs_diff(p.letters.len());
    let k = longest * 18 / 100;
    if diff <= k && (w.mask ^ p.mask).count_ones() as usize <= 2 * k && words::within(&w.letters, &p.letters, k) {
        return true;
    }
    w.phonetic == p.phonetic
        && p.phonetic.len >= 3
        && diff <= longest / 2
        && words::within(&w.letters, &p.letters, longest / 2)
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
