#![allow(dead_code, reason = "shared by several test binaries; each uses a subset")]

use vf_core::{
    AppId, DictionaryEntry, EntryId, EntryKind, EntrySource, EntryStatus, MatchMode, ReplacementRule, RulePhase,
};

pub fn rule(id: i64, pattern: &str, mode: MatchMode, replace: &str) -> ReplacementRule {
    ReplacementRule {
        id,
        entry: None,
        pattern: pattern.into(),
        mode,
        replace: replace.into(),
        apps: Vec::new(),
        priority: 0,
        phase: RulePhase::Both,
        status: EntryStatus::Active,
        hit_count: 0,
        last_hit_at: None,
    }
}

pub fn entry(id: i64, term: &str) -> DictionaryEntry {
    DictionaryEntry {
        id: EntryId(id),
        term: term.into(),
        heard_as: Vec::new(),
        kind: EntryKind::Vocab,
        expansion: None,
        apps: Vec::new(),
        source: EntrySource::Manual,
        status: EntryStatus::Active,
        stt_bias: true,
        case_sensitive: false,
        hits: 0,
        misses: 0,
        created_at: "2026-12-01T00:00:00Z".into(),
        last_used_at: None,
    }
}

pub fn app(name: &str) -> AppId {
    AppId(name.into())
}

pub fn text_all() -> vf_core::Text {
    vf_core::Text { fillers: true, spoken_punctuation: true, scratch_that: true, ..Default::default() }
}

pub fn text_none() -> vf_core::Text {
    vf_core::Text { fillers: false, spoken_punctuation: false, scratch_that: false, ..Default::default() }
}
