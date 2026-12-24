mod common;

use common::{app, entry};
use vf_core::{CorrectionEvent, DictationId, EditOp, EntryKind, EntrySource, EntryStatus, Stage};
use vf_text::{metrics, vocab};

fn correction(at: &str, pairs: &[(&str, &str)]) -> CorrectionEvent {
    CorrectionEvent {
        dictation: DictationId(1),
        via: EntrySource::HistoryEdit,
        pasted: String::new(),
        fin: String::new(),
        ops: pairs.iter().map(|(f, t)| EditOp::Sub { from: (*f).into(), to: (*t).into(), at: 0 }).collect(),
        edit_distance_words: 1,
        edit_rate: 0.1,
        stage: Stage::Stt,
        created_at: at.into(),
    }
}

#[test]
fn edit_rate_counts_word_edits_per_pasted_word() {
    assert_eq!(metrics::edit_rate("a b c d", "a x c d"), 0.25);
    assert_eq!(metrics::edit_rate("a b c d", "a b c d"), 0.0);
    assert_eq!(metrics::edit_rate("", "x"), 1.0);
    assert_eq!(metrics::edit_rate("deploy to cooper net ease", "deploy to Kubernetes"), 0.6);
    assert_eq!(metrics::word_distance("one two three", "one three four"), 2);
}

#[test]
fn zero_edit_rate_is_the_share_of_clean_dictations() {
    assert_eq!(metrics::zero_edit_rate(&[0.0, 0.5, 0.0, 0.1]), 0.5);
    assert_eq!(metrics::zero_edit_rate(&[]), 0.0);
}

#[test]
fn repeat_error_rate_counts_corrections_seen_before() {
    let events = [
        correction("2026-12-03", &[("americans", "Amerikans")]),
        correction("2026-12-01", &[("Americans", "Amerikans")]),
        correction("2026-12-02", &[("jon", "John")]),
        correction("2026-12-04", &[("teh", "the")]),
    ];
    assert_eq!(metrics::repeat_error_rate(&events), 0.25);
    assert_eq!(metrics::repeat_error_rate(&[]), 0.0);
}

#[test]
fn vocab_puts_app_scoped_terms_first_and_filters_the_rest() {
    let mut scoped = entry(1, "Grafana");
    scoped.apps = vec![app("code")];
    let mut other_app = entry(2, "Figma");
    other_app.apps = vec![app("slack")];
    let mut popular = entry(3, "Kubernetes");
    popular.hits = 9;
    let quiet = entry(4, "Postgres");
    let mut candidate = entry(5, "Candidate");
    candidate.status = EntryStatus::Candidate;
    let mut no_bias = entry(6, "NoBias");
    no_bias.stt_bias = false;
    let mut snippet = entry(7, "Snippet");
    snippet.kind = EntryKind::Snippet;
    let dup = entry(8, "kubernetes");
    let entries = [quiet, dup, other_app, candidate, no_bias, snippet, popular, scoped];

    assert_eq!(vocab::select(&entries, Some(&app("code")), 50), ["Grafana", "Kubernetes", "Postgres"]);
    assert_eq!(vocab::select(&entries, None, 50), ["Kubernetes", "Postgres"]);
    assert_eq!(vocab::select(&entries, Some(&app("code")), 2), ["Grafana", "Kubernetes"]);
}

#[test]
fn vocab_caps_at_n() {
    let entries: Vec<_> = (0..80).map(|i| entry(i, &format!("term{i:02}"))).collect();
    assert_eq!(vocab::select(&entries, None, 50).len(), 50);
}
