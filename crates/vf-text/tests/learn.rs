mod common;

use common::{entry, text_all};
use vf_core::{DictionaryEntry, EditOp, EntryId, EntrySource, EntryStatus, RulePhase, Suggestion};
use vf_text::learn::{Learned, align, observe};
use vf_text::{replace, rules};

const NOW: &str = "2026-12-24T12:00:00Z";
const JFK: &str =
    "And so my fellow Americans, ask not what your country can do for you, ask what you can do for your country.";

fn sub(from: &str, to: &str, at: u32) -> EditOp {
    EditOp::Sub { from: from.into(), to: to.into(), at }
}

/// The dictionary as the app keeps it: corrections go in through `observe`, answers through the real store.
struct App(vf_store::Store);

impl App {
    fn new() -> App {
        App(vf_store::Store::open_in_memory().unwrap())
    }

    fn correct(&self, pasted: &str, fin: &str) -> Vec<Suggestion> {
        let (dict, rules) = (self.0.dictionary().unwrap(), self.0.rules().unwrap());
        let l = observe(&align(pasted, fin), &dict, &rules, EntrySource::HistoryEdit, NOW);
        self.0.save_learned(&l.entries, &l.rules, &l.asked).unwrap()
    }

    fn accept(&self, pasted: &str, fin: &str) {
        for s in self.correct(pasted, fin) {
            self.0.answer_suggestion(s.id, true).unwrap();
        }
    }

    fn word(&self, term: &str) -> DictionaryEntry {
        self.0.dictionary().unwrap().into_iter().find(|e| e.term == term).unwrap()
    }

    fn pipeline(&self, raw: &str, llm: Option<&str>) -> String {
        let rules = self.0.rules().unwrap();
        let text = rules::apply(raw, &text_all());
        let (text, _) = replace::apply(&text, &rules, None, RulePhase::PostStt);
        match llm {
            Some(llm_out) => replace::apply(llm_out, &rules, None, RulePhase::PostLlm).0,
            None => text,
        }
    }
}

fn pairs(s: &[Suggestion]) -> Vec<(&str, &str)> {
    s.iter().map(|s| (s.heard.as_str(), s.term.as_str())).collect()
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
fn a_correction_only_suggests_however_often_it_is_made() {
    let app = App::new();
    let raw = "check cooper net ease";
    for _ in 0..3 {
        let asked = app.correct("deploy to cooper net ease", "deploy to Kubernetes");
        assert_eq!(pairs(&asked), [("cooper net ease", "Kubernetes")]);
        assert_eq!(app.pipeline(raw, None), raw);
    }
    assert_eq!(app.0.rules().unwrap().len(), 1, "the same fix is one suggestion");
    let word = app.word("Kubernetes");
    assert_eq!((word.status, word.misses), (EntryStatus::Candidate, 3));
    assert_eq!(word.heard_as, ["cooper net ease"]);
}

#[test]
fn a_yes_applies_from_the_next_dictation_also_after_the_llm() {
    let app = App::new();
    let fin = JFK.replace("fellow Americans", "phellow Amerikans");
    app.accept(JFK, &fin);
    assert_eq!(app.pipeline(JFK, None), fin);
    let llm_out = "And so, my fellow Americans: ask not what your country can do for you.";
    assert_eq!(app.pipeline(JFK, Some(llm_out)), llm_out.replace("fellow Americans", "phellow Amerikans"));
    assert_eq!(app.word("phellow Amerikans").status, EntryStatus::Active);
    assert!(app.0.suggestions().unwrap().is_empty());
    assert!(app.correct(JFK, &fin).is_empty(), "nothing left to ask");
}

#[test]
fn a_no_is_remembered_for_that_pair_only() {
    let app = App::new();
    let asked = app.correct("ask cooper net ease", "ask Kubernetes");
    app.0.answer_suggestion(asked[0].id, false).unwrap();
    assert_eq!(app.word("Kubernetes").status, EntryStatus::Rejected);
    assert!(app.correct("ask cooper net ease", "ask Kubernetes").is_empty(), "refused pairs are not asked again");

    let asked = app.correct("ask kubernettis", "ask Kubernetes");
    assert_eq!(pairs(&asked), [("kubernettis", "Kubernetes")]);
    app.0.answer_suggestion(asked[0].id, true).unwrap();
    assert_eq!(app.word("Kubernetes").heard_as, ["kubernettis"]);
    assert_eq!(app.pipeline("cooper net ease heard kubernettis", None), "cooper net ease heard Kubernetes");
}

/// Everyday words come back in every dictation, so a rule that writes or replaces one does harm.
#[test]
fn everyday_words_are_never_suggested() {
    for (pasted, fin) in [
        // From the measured runs, where learning made 52 of 293 transcripts worse.
        ("we all agree", "we old agree"),
        ("it is already done", "it is already and done"),
        ("change the infinitive", "change the infinite of"),
        ("five minute walk", "five-minute walk"),
        ("in 5 minutes", "in 5-minute"),
        ("The mom test", "the MOM test"),
        ("you’ve been", "you've bean"),
        ("the company's plan", "the companies plan"),
        // One everyday word stays itself, whatever it was meant to be once.
        ("Use the cloud model.", "Use the Claude model."),
        ("my fellow Americans.", "my fellow Amerikans."),
        ("Restart the doctor.", "Restart the dockr."),
        ("The \"cloud\", again", "The \"Claude\", again"),
    ] {
        let learned = observe(&align(pasted, fin), &[], &[], EntrySource::HistoryEdit, NOW);
        assert_eq!(learned, Learned::default(), "{pasted:?} -> {fin:?}");
    }
    for (pasted, fin, heard, term) in [
        ("run cooper net ease", "run Kubernetes", "cooper net ease", "Kubernetes"),
        ("ask jon", "ask Jonn", "jon", "Jonn"),
        ("use cloud code here", "use Claude Code here", "cloud code", "Claude Code"),
        ("the get hub repo", "the GitHub repo", "get hub", "GitHub"),
    ] {
        let learned = observe(&align(pasted, fin), &[], &[], EntrySource::HistoryEdit, NOW);
        assert_eq!(learned.asked, [(heard.to_string(), term.to_string())], "{pasted:?} -> {fin:?}");
    }
}

#[test]
fn the_same_pair_twice_in_one_correction_is_asked_once() {
    let app = App::new();
    assert_eq!(app.correct("cube control and cube control", "kubectl and kubectl").len(), 1);
}

#[test]
fn content_edits_are_not_learned() {
    for (pasted, fin) in [
        ("meet on Monday", "meet on Tuesday"),
        ("the plan works", "The plan works"),
        ("Hello, world", "Hello. world"),
        ("go to it", "go too it"),
        ("we shipped the release to everyone today", "we cancelled it"),
        ("call the vendor", "email the vendor"),
    ] {
        let learned = observe(&align(pasted, fin), &[], &[], EntrySource::HistoryEdit, NOW);
        assert_eq!(learned, Learned::default(), "{pasted:?} -> {fin:?}");
    }
}

#[test]
fn a_new_form_of_an_active_word_waits_for_its_own_yes() {
    let app = App::new();
    app.0.save_entry(&DictionaryEntry { id: EntryId(0), ..entry(0, "Kubernetes") }).unwrap();
    let asked = app.correct("on cooper net ease", "on Kubernetes");
    assert_eq!(asked.len(), 1);
    let word = app.word("Kubernetes");
    assert_eq!(word.status, EntryStatus::Active);
    assert!(word.heard_as.is_empty(), "not a heard form yet");
    app.0.save_entry(&DictionaryEntry { stt_bias: false, ..word }).unwrap();
    assert_eq!(app.pipeline("on cooper net ease", None), "on cooper net ease", "saving the word is not a yes");

    app.0.answer_suggestion(asked[0].id, true).unwrap();
    assert_eq!(app.word("Kubernetes").heard_as, ["cooper net ease"]);
    assert_eq!(app.pipeline("on cooper net ease", None), "on Kubernetes");
}

#[test]
fn editing_a_learned_spelling_back_rejects_it() {
    let app = App::new();
    let fin = JFK.replace("fellow Americans", "phellow Amerikans");
    app.accept(JFK, &fin);
    assert!(app.correct(&fin, JFK).is_empty());
    assert_eq!(app.word("phellow Amerikans").status, EntryStatus::Rejected);
    assert_eq!(app.pipeline(JFK, None), JFK);
    assert!(app.correct(JFK, &fin).is_empty(), "rejected rules are never revived");
}

#[test]
fn editing_one_form_back_keeps_the_others() {
    let app = App::new();
    app.accept("the superbase page", "the Supabase page");
    app.accept("the soupabase page", "the Supabase page");
    app.correct("the Supabase page", "the soupabase page");
    let word = app.word("Supabase");
    assert_eq!((word.status, word.heard_as), (EntryStatus::Active, vec!["superbase".to_string()]));
    assert_eq!(app.pipeline("superbase soupabase", None), "Supabase soupabase");
}

#[test]
fn a_yes_takes_the_heard_form_over_from_another_word() {
    let app = App::new();
    app.accept("ask jon", "ask Jonn");
    app.accept("ask jon", "ask Jonny");
    assert_eq!(app.pipeline("ask jon", None), "ask Jonny");
    assert_eq!(app.word("Jonn").status, EntryStatus::Rejected);
}
