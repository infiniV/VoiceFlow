//! Sentences and corrections that earlier rules damaged. Every sentence here is said on purpose, so the default
//! settings must leave it alone, and one correction must never change the next dictation.

#[path = "common/sentences.rs"]
mod sentences;

use sentences::SENTENCES;
use vf_core::{EntrySource, RulePhase, Text};
use vf_text::{learn, replace, rules};

/// (pasted, corrected to, said next). The next dictation must come out as said.
const EDITS: &[(&str, &str, &str)] = &[
    ("Put it over their.", "Put it over there.", "Their tests are failing."),
    ("I want to by it.", "I want to buy it.", "Sort by date and group by user."),
    ("Merge the to branches.", "Merge the two branches.", "I want to go to the store."),
    ("Check the right path.", "Check the write path.", "Is that the right answer?"),
    ("Update the red model.", "Update the read model.", "Make the button red."),
    ("The affect is small.", "The effect is small.", "Does this affect users?"),
    ("Use cloud code here.", "Use Claude Code here.", "Our cloud code runs on AWS."),
    ("Ask clawed about it.", "Ask Claude about it.", "The cat clawed the sofa."),
    ("Use the cloud model.", "Use the Claude model.", "Deploy to the cloud."),
    ("Fix the form.", "Fix the from.", "Submit the form."),
    ("Then we ship.", "Than we ship.", "Then run the tests."),
    ("Use tokyo for async.", "Use tokio for async.", "I am flying to Tokyo."),
    ("Open the superbase dashboard.", "Open the Supabase dashboard.", "Superbase is down."),
    ("Delete the cash.", "Delete the cache.", "Pay in cash."),
    // More of the same kinds.
    ("Restart the pie test run.", "Restart the pytest run.", "Bake a pie test one first."),
    ("Rename the rapper function.", "Rename the wrapper function.", "The rapper sold out the show."),
    ("Check the break point.", "Check the breakpoint.", "At the break point we rest."),
    ("Run it in doctor.", "Run it in Docker.", "Call the doctor."),
    ("Push to get hub.", "Push to GitHub.", "Get hub caps for the car."),
];

#[test]
fn default_rules_leave_normal_speech_alone() {
    let cfg = Text::default();
    let failures: Vec<String> = SENTENCES
        .iter()
        .filter_map(|(said, want)| {
            let got = rules::apply(said, &cfg);
            (got != *want).then(|| format!("{said:?} -> {got:?}, want {want:?}"))
        })
        .collect();
    assert!(failures.is_empty(), "{} of {} changed:\n{}", failures.len(), SENTENCES.len(), failures.join("\n"));
}

#[test]
fn one_correction_never_changes_the_next_dictation() {
    let mut failures = Vec::new();
    for (pasted, fin, next) in EDITS {
        let store = vf_store::Store::open_in_memory().unwrap();
        let l = learn::observe(&learn::align(pasted, fin), &[], &[], EntrySource::HistoryEdit, "now");
        let asked = store.save_learned(&l.entries, &l.rules, &l.asked).unwrap();
        let dictate = |said: &str| replace::apply(said, &store.rules().unwrap(), None, RulePhase::PostStt).0;
        let got = dictate(next);
        if got != *next {
            failures.push(format!("{pasted:?} => {fin:?}: {next:?} -> {got:?}"));
        }
        // A yes is worth asking for: it fixes the sentence it came from.
        for s in &asked {
            store.answer_suggestion(s.id, true).unwrap();
        }
        let got = dictate(pasted);
        if !asked.is_empty() && got != *fin {
            failures.push(format!("{pasted:?} => {fin:?}: after a yes it is {got:?}"));
        }
    }
    assert!(failures.is_empty(), "{} of {} changed:\n{}", failures.len(), EDITS.len(), failures.join("\n"));
}

fn rules_of_snippet(name: &str, expansion: &str) -> Vec<vf_core::ReplacementRule> {
    let store = vf_store::Store::open_in_memory().unwrap();
    store
        .save_entry(&vf_core::DictionaryEntry {
            id: vf_core::EntryId(0),
            term: name.into(),
            heard_as: vec![],
            kind: vf_core::EntryKind::Snippet,
            expansion: Some(expansion.into()),
            apps: vec![],
            source: EntrySource::Manual,
            status: vf_core::EntryStatus::Active,
            stt_bias: false,
            case_sensitive: false,
            hits: 0,
            misses: 0,
            created_at: "now".into(),
            last_used_at: None,
        })
        .unwrap();
    store.rules().unwrap()
}

/// Learning leaves everyday words alone; what the user typed as a snippet may be nothing else.
#[test]
fn a_snippet_of_everyday_words_is_never_blocked() {
    let rules = rules_of_snippet("address", "the green house on the hill");
    let said = replace::apply("Send it to address", &rules, None, RulePhase::PostStt).0;
    assert_eq!(said, "Send it to the green house on the hill");
    let l = learn::observe(&learn::align("Send it to address", &said), &[], &[], EntrySource::HistoryEdit, "now");
    assert!(l.rules.is_empty(), "the same change made by hand is not learned: {:?}", l.rules);
}

#[test]
fn an_old_snippet_writes_its_longer_text() {
    let rules = rules_of_snippet("sig", "Best,\nsig team");
    let said = replace::apply("Ship it on Friday. Sig", &rules, None, RulePhase::PostStt).0;
    assert_eq!(said, "Ship it on Friday. Best,\nsig team");
    assert_eq!(replace::apply(&said, &rules, None, RulePhase::PostLlm).0, said, "it does not grow after the AI pass");
}
