mod common;

use common::{entry, rule, text_all};
use vf_core::{DictionaryEntry, EditOp, EntryId, EntrySource, EntryStatus, MatchMode, ReplacementRule, RulePhase};
use vf_text::learn::{Learned, align, observe};
use vf_text::{replace, rules};

const NOW: &str = "2026-12-24T12:00:00Z";
const JFK: &str =
    "And so my fellow Americans, ask not what your country can do for you, ask what you can do for your country.";

fn sub(from: &str, to: &str, at: u32) -> EditOp {
    EditOp::Sub { from: from.into(), to: to.into(), at }
}

/// Stands in for the store: assigns ids to new rows and upserts the rest, linking new rules to new entries.
#[derive(Default)]
struct Store {
    dict: Vec<DictionaryEntry>,
    rules: Vec<ReplacementRule>,
    next: i64,
}

impl Store {
    fn persist(&mut self, learned: &Learned) {
        let mut new_ids = Vec::new();
        for e in &learned.entries {
            let mut e = e.clone();
            if e.id.0 == 0 {
                self.next += 1;
                e.id = EntryId(self.next);
                new_ids.push((e.term.clone(), e.id));
                self.dict.push(e);
            } else if let Some(slot) = self.dict.iter_mut().find(|d| d.id == e.id) {
                *slot = e;
            }
        }
        for r in &learned.rules {
            let mut r = r.clone();
            if r.entry == Some(EntryId(0)) {
                r.entry = new_ids.iter().find(|(t, _)| *t == r.replace).map(|(_, id)| *id);
            }
            if r.id == 0 {
                self.next += 1;
                r.id = self.next;
                self.rules.push(r);
            } else if let Some(slot) = self.rules.iter_mut().find(|o| o.id == r.id) {
                *slot = r;
            }
        }
    }

    fn observe(&mut self, pasted: &str, fin: &str, confirmed: bool) -> Learned {
        let learned = observe(&align(pasted, fin), &self.dict, &self.rules, EntrySource::HistoryEdit, confirmed, NOW);
        self.persist(&learned);
        learned
    }

    fn pipeline(&self, raw: &str, llm: Option<&str>) -> String {
        let text = rules::apply(raw, &text_all());
        let (text, _) = replace::apply(&text, &self.rules, None, RulePhase::PostStt);
        match llm {
            Some(llm_out) => replace::apply(llm_out, &self.rules, None, RulePhase::PostLlm).0,
            None => text,
        }
    }
}

#[test]
fn aligner_cases() {
    let cases: &[(&str, &str, Vec<EditOp>)] = &[
        (
            "deploy to cooper net ease today",
            "deploy to Kubernetes today",
            vec![sub("cooper net ease", "Kubernetes", 2)],
        ),
        ("we run cooper net ease.", "we run Kubernetes.", vec![sub("cooper net ease", "Kubernetes", 2)]),
        ("same words here", "same words here", vec![]),
        ("I love Americans.", "I love Amerikans.", vec![sub("Americans", "Amerikans", 2)]),
        ("my fellow Americans, ask not", "my fellow Amerikans, ask not", vec![sub("Americans", "Amerikans", 2)]),
        ("send the the file", "send the file", vec![EditOp::Del { from: "the".into(), at: 2 }]),
        ("call me", "call me tomorrow", vec![EditOp::Ins { to: "tomorrow".into(), at: 2 }]),
        (
            "ask Jon about cooper net ease",
            "ask John about Kubernetes",
            vec![sub("Jon", "John", 1), sub("cooper net ease", "Kubernetes", 3)],
        ),
        ("Hello, world", "Hello. world", vec![sub("Hello,", "Hello.", 0)]),
        ("", "hi there", vec![EditOp::Ins { to: "hi there".into(), at: 0 }]),
        ("hi there", "", vec![EditOp::Del { from: "hi there".into(), at: 0 }]),
        ("the get hub repo", "the GitHub repo", vec![sub("get hub", "GitHub", 1)]),
    ];
    for (pasted, fin, want) in cases {
        assert_eq!(&align(pasted, fin), want, "align({pasted:?}, {fin:?})");
    }
}

#[test]
fn unconfirmed_pair_needs_two_occurrences() {
    let mut store = Store::default();
    let first = store.observe("deploy to cooper net ease", "deploy to Kubernetes", false);
    assert!(first.promoted.is_empty());
    assert_eq!(first.entries.len(), 1);
    assert_eq!(first.entries[0].status, EntryStatus::Candidate);
    assert_eq!(first.entries[0].heard_as, ["cooper net ease"]);
    assert_eq!(first.rules.len(), 1);
    assert_eq!(first.rules[0].status, EntryStatus::Candidate);
    assert_eq!(first.rules[0].entry, Some(EntryId(0)));
    assert_eq!(store.pipeline("check cooper net ease", None), "check cooper net ease");

    let second = store.observe("restart cooper net ease", "restart Kubernetes", false);
    assert_eq!(second.promoted.len(), 1);
    assert_eq!(second.promoted[0].term, "Kubernetes");
    assert_eq!(second.promoted[0].status, EntryStatus::Active);
    assert_eq!(second.rules[0].status, EntryStatus::Active);
    assert_eq!(store.rules.len(), 1, "the second occurrence updates the same rule");
    assert_eq!(store.rules[0].entry, Some(store.dict[0].id));
    assert_eq!(store.dict[0].misses, 2);
    assert_eq!(store.pipeline("check cooper net ease", None), "check Kubernetes");

    let third = store.observe("scale cooper net ease", "scale Kubernetes", false);
    assert!(third.promoted.is_empty(), "already active");
}

#[test]
fn confirmed_pair_activates_on_first_occurrence() {
    let mut store = Store::default();
    let learned = store.observe("deploy to cooper net ease", "deploy to Kubernetes", true);
    assert_eq!(learned.promoted.len(), 1);
    assert_eq!(learned.rules[0].status, EntryStatus::Active);
    assert_eq!(learned.rules[0].phase, RulePhase::Both);
    assert_eq!(learned.rules[0].mode, MatchMode::WordCi);
    assert_eq!(store.pipeline("check cooper net ease", None), "check Kubernetes");
}

#[test]
fn same_pair_twice_in_one_correction_counts_once() {
    let mut store = Store::default();
    let learned = store.observe("Americans and Americans", "Amerikans and Amerikans", false);
    assert!(learned.promoted.is_empty());
    assert_eq!(learned.rules.len(), 1);
    assert_eq!(learned.rules[0].status, EntryStatus::Candidate);
}

#[test]
fn history_edit_then_redictation_pastes_the_learned_spelling() {
    let mut store = Store::default();
    let pasted = store.pipeline(JFK, None);
    assert_eq!(pasted, JFK);
    let fin = pasted.replace("Americans", "Amerikans");
    let learned = store.observe(&pasted, &fin, true);
    assert_eq!(learned.promoted.iter().map(|e| e.term.as_str()).collect::<Vec<_>>(), ["Amerikans"]);
    let again = store.pipeline(JFK, None);
    assert!(again.contains("Amerikans"), "{again}");
    assert_eq!(again, fin);
}

#[test]
fn rules_after_the_llm_restore_a_learned_spelling() {
    let mut store = Store::default();
    store.observe(JFK, &JFK.replace("Americans", "Amerikans"), true);
    let llm_out = "And so, my fellow Americans: ask not what your country can do for you.";
    let out = store.pipeline(JFK, Some(llm_out));
    assert_eq!(out, "And so, my fellow Amerikans: ask not what your country can do for you.");
}

#[test]
fn content_edits_are_not_learned() {
    let mut store = Store::default();
    for (pasted, fin) in [
        ("meet on Monday", "meet on Tuesday"),
        ("the plan works", "The plan works"),
        ("Hello, world", "Hello. world"),
        ("go to it", "go too it"),
        ("we shipped the release to everyone today", "we cancelled it"),
        ("call the vendor", "email the vendor"),
    ] {
        let learned = store.observe(pasted, fin, true);
        assert_eq!(learned, Learned::default(), "{pasted:?} -> {fin:?}");
    }
}

#[test]
fn existing_entry_gains_a_heard_form_and_a_linked_rule() {
    let mut store = Store { dict: vec![entry(4, "Kubernetes")], next: 10, ..Default::default() };
    let learned = store.observe("on cooper net ease", "on Kubernetes", true);
    assert_eq!(learned.entries.len(), 1);
    assert_eq!(learned.entries[0].id, EntryId(4));
    assert_eq!(learned.entries[0].heard_as, ["cooper net ease"]);
    assert!(learned.promoted.is_empty(), "the manual entry was already active");
    assert_eq!(learned.rules[0].entry, Some(EntryId(4)));
}

#[test]
fn editing_a_learned_spelling_back_rejects_it() {
    let mut store = Store::default();
    store.observe(JFK, &JFK.replace("Americans", "Amerikans"), true);
    let pasted = store.pipeline(JFK, None);
    let learned = store.observe(&pasted, JFK, true);
    assert!(learned.promoted.is_empty());
    assert_eq!(learned.rules.len(), 1);
    assert_eq!(learned.rules[0].status, EntryStatus::Rejected);
    assert_eq!(learned.entries.len(), 1);
    assert_eq!(learned.entries[0].status, EntryStatus::Rejected);
    assert_eq!(store.pipeline(JFK, None), JFK);

    let again = store.observe(JFK, &JFK.replace("Americans", "Amerikans"), true);
    assert_eq!(again, Learned::default(), "rejected rules are never revived");
}

#[test]
fn activating_a_pair_rejects_other_fixes_for_the_same_heard_form() {
    let mut old = rule(7, "jon", MatchMode::WordCi, "Jonn");
    old.entry = Some(EntryId(1));
    let mut store = Store { dict: vec![entry(1, "Jonn")], rules: vec![old], next: 10 };
    let learned = observe(&[sub("Jon", "John", 0)], &store.dict, &store.rules, EntrySource::FixLast, true, NOW);
    store.persist(&learned);
    let statuses: Vec<(i64, &str, EntryStatus)> =
        store.rules.iter().map(|r| (r.id, r.replace.as_str(), r.status)).collect();
    assert_eq!(statuses, [(7, "Jonn", EntryStatus::Rejected), (12, "John", EntryStatus::Active)]);
    assert_eq!(replace::apply("ask jon", &store.rules, None, RulePhase::PostStt).0, "ask John");
}
