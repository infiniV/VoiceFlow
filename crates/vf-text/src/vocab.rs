use std::cmp::Reverse;
use vf_core::{AppId, DictionaryEntry, EntryKind, EntryStatus};

/// Up to `n` active vocab terms with `stt_bias`, scoped to `app` first.
///
/// Entries scoped to `app` come first, then global ones; entries scoped only to other apps are left out. Within each
/// group: most hits, then most recently used, then newest. Snippets are never sent; terms are deduplicated
/// case-insensitively.
pub fn select(entries: &[DictionaryEntry], app: Option<&AppId>, n: usize) -> Vec<String> {
    let mut picked: Vec<(bool, &DictionaryEntry)> = entries
        .iter()
        .filter(|e| e.status == EntryStatus::Active && e.stt_bias && e.kind != EntryKind::Snippet)
        .filter(|e| !e.term.trim().is_empty())
        .filter_map(|e| {
            if e.apps.is_empty() {
                Some((false, e))
            } else if app.is_some_and(|a| e.apps.contains(a)) {
                Some((true, e))
            } else {
                None
            }
        })
        .collect();
    picked.sort_by(|(sa, a), (sb, b)| {
        (Reverse(*sa), Reverse(a.hits), Reverse(&a.last_used_at), Reverse(&a.created_at), &a.term).cmp(&(
            Reverse(*sb),
            Reverse(b.hits),
            Reverse(&b.last_used_at),
            Reverse(&b.created_at),
            &b.term,
        ))
    });
    let mut out: Vec<String> = Vec::with_capacity(n.min(picked.len()));
    for (_, e) in picked {
        if out.len() == n {
            break;
        }
        let term = e.term.trim();
        if !out.iter().any(|t| t.to_lowercase() == term.to_lowercase()) {
            out.push(term.to_string());
        }
    }
    out
}
