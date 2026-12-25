use crate::words;
use std::collections::HashSet;
use vf_core::{CorrectionEvent, EditOp};

/// Word-level Levenshtein distance between `pasted` and `fin` (whitespace-separated words, compared exactly).
pub fn word_distance(pasted: &str, fin: &str) -> u32 {
    let a: Vec<&str> = pasted.split_whitespace().collect();
    let b: Vec<&str> = fin.split_whitespace().collect();
    words::distance(&a, &b) as u32
}

/// Word edits divided by pasted words.
pub fn edit_rate(pasted: &str, fin: &str) -> f32 {
    let n = pasted.split_whitespace().count().max(1);
    word_distance(pasted, fin) as f32 / n as f32
}

/// Share of dictations with an edit rate of zero.
pub fn zero_edit_rate(edit_rates: &[f32]) -> f32 {
    if edit_rates.is_empty() {
        return 0.0;
    }
    edit_rates.iter().filter(|&&r| r == 0.0).count() as f32 / edit_rates.len() as f32
}

/// Share of corrections that repeat a substitution already corrected before.
///
/// Corrections are taken in `created_at` order. A substitution is the pair (heard lowercased, fixed).
pub fn repeat_error_rate(corrections: &[CorrectionEvent]) -> f32 {
    if corrections.is_empty() {
        return 0.0;
    }
    let mut ordered: Vec<&CorrectionEvent> = corrections.iter().collect();
    ordered.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    let mut seen: HashSet<(String, &str)> = HashSet::new();
    let mut repeats = 0;
    for c in ordered {
        let pairs: Vec<(String, &str)> = c
            .ops
            .iter()
            .filter_map(|op| match op {
                EditOp::Sub { from, to, .. } => Some((from.to_lowercase(), to.as_str())),
                _ => None,
            })
            .collect();
        if pairs.iter().any(|p| seen.contains(p)) {
            repeats += 1;
        }
        seen.extend(pairs);
    }
    repeats as f32 / corrections.len() as f32
}
