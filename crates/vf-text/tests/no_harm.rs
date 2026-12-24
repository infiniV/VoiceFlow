//! Sentences and corrections that earlier rules damaged. Every sentence here is said on purpose, so the default
//! settings must leave it alone, and one correction must never change the next dictation.

use vf_core::{EntrySource, RulePhase, Text};
use vf_text::{learn, replace, rules};

/// (said, wanted) with default settings. The first 13 come from the product review.
const SENTENCES: &[(&str, &str)] = &[
    ("The trial period ends on Friday.", "The trial period ends on Friday."),
    (
        "Add a colon after the key and a comma after the value.",
        "Add a colon after the key and a comma after the value.",
    ),
    ("Remove the trailing comma in package.json.", "Remove the trailing comma in package.json."),
    ("Split on the comma, then trim each part.", "Split on the comma, then trim each part."),
    ("Print a new line after each row.", "Print a new line after each row."),
    ("The new line item needs a price.", "The new line item needs a price."),
    ("Use a 5 mm drill bit.", "Use a 5 mm drill bit."),
    ("The ER was full.", "The ER was full."),
    ("Scratch that itch with a small refactor.", "Scratch that itch with a small refactor."),
    (
        "Refactor the parser. Fix the tests. No wait, scratch that. Only fix the tests.",
        "Refactor the parser. Fix the tests. No wait, scratch that. Only fix the tests.",
    ),
    (
        "Run it on src slash main dot rs with dash dash verbose.",
        "Run it on src slash main dot rs with dash dash verbose.",
    ),
    ("Uh, I think, um, we should, you know, ship it.", "I think, we should, you know, ship it."),
    ("Add a question mark icon to the toolbar.", "Add a question mark icon to the toolbar."),
    // Developer speech and other words the rules could take for a filler or for loose punctuation.
    ("Make the column a period instead of a semicolon.", "Make the column a period instead of a semicolon."),
    ("Escape the newline and the colon in the YAML key.", "Escape the newline and the colon in the YAML key."),
    ("Edit the .env file and the .github folder.", "Edit the .env file and the .github folder."),
    ("Port it to .NET and listen on :8080.", "Port it to .NET and listen on :8080."),
    ("Run cd .. and then git add . again.", "Run cd .. and then git add . again."),
    ("Mark the rule !important, then use ::before.", "Mark the rule !important, then use ::before."),
    ("The gap is 5 um wide.", "The gap is 5 um wide."),
    ("Train the HMM on the UM data set.", "Train the HMM on the UM data set."),
    ("The battery holds 100 Ah.", "The battery holds 100 Ah."),
    ("Uh oh, the build is red.", "Uh oh, the build is red."),
    ("Um, useState is wrong here.", "useState is wrong here."),
    ("So, uh, npm install fails, um.", "So, npm install fails."),
    ("I think um... we should wait.", "I think we should wait."),
    ("Umm, the er diagram is stale.", "The er diagram is stale."),
    ("He typed \"well uh\" and left.", "He typed \"well uh\" and left."),
];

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
