mod common;

use common::{app, rule, text_all, text_none};
use vf_core::{EntryStatus, MatchMode, ReplacementRule, RulePhase};
use vf_text::{replace, rules};

enum Run {
    Rules(vf_core::Text),
    Replace { rules: Vec<ReplacementRule>, app: Option<&'static str>, pass: RulePhase, hits: Vec<i64> },
}

struct Row {
    name: &'static str,
    input: &'static str,
    run: Run,
    want: &'static str,
}

fn r(name: &'static str, input: &'static str, want: &'static str) -> Row {
    Row { name, input, run: Run::Rules(text_all()), want }
}

fn off(name: &'static str, input: &'static str) -> Row {
    Row { name, input, run: Run::Rules(text_none()), want: input }
}

fn rp(name: &'static str, rules: Vec<ReplacementRule>, input: &'static str, want: &'static str, hits: &[i64]) -> Row {
    Row { name, input, run: Run::Replace { rules, app: None, pass: RulePhase::PostStt, hits: hits.to_vec() }, want }
}

fn with(f: impl FnOnce(&mut ReplacementRule), mut base: ReplacementRule) -> ReplacementRule {
    f(&mut base);
    base
}

fn rows() -> Vec<Row> {
    use MatchMode::{Exact, Fuzzy, WordCi};
    let slack = |r: &mut ReplacementRule| r.apps = vec![app("slack")];
    vec![
        r("filler at start", "Um, I think it works.", "I think it works."),
        r("filler mid sentence", "So, uh, we went home.", "So, we went home."),
        r("filler before final period", "It works, um.", "It works."),
        r("lowercase filler", "uh hello there", "hello there"),
        r("filler-like words kept", "umbrella and hummus, er, hmmm", "umbrella and hummus, hmmm"),
        off("fillers off", "Um, hello."),
        r("spoken comma", "hello comma world", "hello, world"),
        r("spoken comma replaces stt comma", "Hello, comma, world.", "Hello, world."),
        r("spoken period capitalizes", "this is done period next one", "this is done. Next one"),
        r("question mark", "is that right question mark", "is that right?"),
        r("exclamation point", "wow exclamation point", "wow!"),
        r("new line", "Dear John comma new line thanks", "Dear John,\nThanks"),
        r("new paragraph", "first part new paragraph second part", "first part\n\nSecond part"),
        r("colon and semicolon", "items colon apples semicolon pears", "items: apples; pears"),
        r("full stop", "done full stop", "done."),
        off("spoken punctuation off", "hello comma world"),
        r(
            "scratch that after a sentence",
            "Let's meet Monday. Scratch that. Let's meet Tuesday.",
            "Let's meet Tuesday.",
        ),
        r("scratch that inline", "buy milk scratch that buy eggs", "buy eggs"),
        r(
            "scratch that keeps earlier sentences",
            "First line. Second line scratch that third line.",
            "First line. Third line.",
        ),
        off("scratch that off", "buy milk scratch that buy eggs"),
        r("collapses spaces and fixes comma spacing", "hello   world ,  again", "hello world, again"),
        r("trims padding", "  padded text  ", "padded text"),
        r("keeps newlines", "line one\nline two", "line one\nline two"),
        r(
            "everything together",
            "Um, send it to Bob comma then new line call Alice period",
            "Send it to Bob, then\nCall Alice.",
        ),
        r(
            "plain text untouched",
            "Ship the 3.14 build to the U.S. team, e.g. Ana.",
            "Ship the 3.14 build to the U.S. team, e.g. Ana.",
        ),
        rp(
            "word ci",
            vec![rule(1, "americans", WordCi, "Amerikans")],
            "Proud Americans here",
            "Proud Amerikans here",
            &[1],
        ),
        rp(
            "multi word heard form",
            vec![rule(2, "cooper net ease", WordCi, "Kubernetes")],
            "deploy to cooper net ease today",
            "deploy to Kubernetes today",
            &[2],
        ),
        rp(
            "punctuation around a match is kept",
            vec![rule(2, "cooper net ease", WordCi, "Kubernetes")],
            "We use Cooper net ease, mostly.",
            "We use Kubernetes, mostly.",
            &[2],
        ),
        rp(
            "whole words only",
            vec![rule(3, "gonna", WordCi, "going to")],
            "the gonnas gonnabe",
            "the gonnas gonnabe",
            &[],
        ),
        rp(
            "lowercase replacement follows capitalization",
            vec![rule(3, "gonna", WordCi, "going to")],
            "Gonna do it, gonna win.",
            "Going to do it, going to win.",
            &[3],
        ),
        rp("exact is case sensitive", vec![rule(4, "AI", Exact, "A.I.")], "AI and ai", "A.I. and ai", &[4]),
        Row {
            name: "app scoped rule hits its app",
            input: "ping the kubes team",
            run: Run::Replace {
                rules: vec![with(slack, rule(5, "kubes", WordCi, "k8s"))],
                app: Some("slack"),
                pass: RulePhase::PostStt,
                hits: vec![5],
            },
            want: "ping the k8s team",
        },
        Row {
            name: "app scoped rule skips other apps",
            input: "ping the kubes team",
            run: Run::Replace {
                rules: vec![with(slack, rule(5, "kubes", WordCi, "k8s"))],
                app: Some("code"),
                pass: RulePhase::PostStt,
                hits: vec![],
            },
            want: "ping the kubes team",
        },
        rp(
            "app scoped rule skips unknown app",
            vec![with(slack, rule(5, "kubes", WordCi, "k8s"))],
            "ping the kubes team",
            "ping the kubes team",
            &[],
        ),
        rp(
            "candidate rules do not run",
            vec![with(|r| r.status = EntryStatus::Candidate, rule(6, "americans", WordCi, "Amerikans"))],
            "Americans",
            "Americans",
            &[],
        ),
        rp(
            "rejected rules do not run",
            vec![with(|r| r.status = EntryStatus::Rejected, rule(6, "americans", WordCi, "Amerikans"))],
            "Americans",
            "Americans",
            &[],
        ),
        Row {
            name: "post-stt rule skipped after the llm",
            input: "teh end",
            run: Run::Replace {
                rules: vec![with(|r| r.phase = RulePhase::PostStt, rule(7, "teh", WordCi, "the"))],
                app: None,
                pass: RulePhase::PostLlm,
                hits: vec![],
            },
            want: "teh end",
        },
        Row {
            name: "post-llm rule runs after the llm",
            input: "teh end",
            run: Run::Replace {
                rules: vec![with(|r| r.phase = RulePhase::PostLlm, rule(7, "teh", WordCi, "the"))],
                app: None,
                pass: RulePhase::PostLlm,
                hits: vec![7],
            },
            want: "the end",
        },
        rp(
            "priority wins",
            vec![rule(8, "colour", WordCi, "color"), with(|r| r.priority = 5, rule(9, "colour", WordCi, "hue"))],
            "nice colour",
            "nice hue",
            &[9],
        ),
        rp(
            "longer pattern wins",
            vec![rule(10, "new", WordCi, "NEW"), rule(11, "new york", WordCi, "New York City")],
            "in new york now",
            "in New York City now",
            &[11],
        ),
        rp(
            "replacements do not chain",
            vec![rule(12, "alpha", WordCi, "beta"), rule(13, "beta", WordCi, "gamma")],
            "alpha beta",
            "beta gamma",
            &[12, 13],
        ),
        rp(
            "fuzzy catches a near spelling",
            vec![rule(14, "Kubernetes", Fuzzy, "Kubernetes")],
            "on cubernetes now",
            "on Kubernetes now",
            &[14],
        ),
        rp(
            "fuzzy catches a split sound-alike",
            vec![rule(14, "Kubernetes", Fuzzy, "Kubernetes")],
            "the cooper netties cluster",
            "the Kubernetes cluster",
            &[14],
        ),
        rp(
            "fuzzy leaves unrelated words",
            vec![rule(14, "Kubernetes", Fuzzy, "Kubernetes")],
            "governments and cucumbers",
            "governments and cucumbers",
            &[],
        ),
        rp(
            "short fuzzy pattern matches exactly only",
            vec![rule(15, "jon", Fuzzy, "Jon")],
            "Jan and jon",
            "Jan and Jon",
            &[15],
        ),
        rp(
            "correct text is not a hit",
            vec![rule(14, "Kubernetes", Fuzzy, "Kubernetes")],
            "Kubernetes is up",
            "Kubernetes is up",
            &[],
        ),
        rp("hyphenated word", vec![rule(16, "e-mail", WordCi, "email")], "send an e-mail", "send an email", &[16]),
        rp("apostrophe in replacement", vec![rule(17, "dont", WordCi, "don't")], "I dont know", "I don't know", &[17]),
        rp("non-ascii replacement", vec![rule(18, "cafe", WordCi, "café")], "the cafe opens", "the café opens", &[18]),
        rp(
            "pattern with punctuation gap",
            vec![rule(19, "node.js", WordCi, "Node.js")],
            "run node.js or node js",
            "run Node.js or node js",
            &[19],
        ),
    ]
}

#[test]
fn rules_and_replacements_table() {
    let rows = rows();
    assert!(rows.len() >= 40, "table has {} rows", rows.len());
    let mut failures = Vec::new();
    for row in &rows {
        let got = match &row.run {
            Run::Rules(cfg) => rules::apply(row.input, cfg),
            Run::Replace { rules, app: a, pass, hits } => {
                let a = a.map(app);
                let (got, got_hits) = replace::apply(row.input, rules, a.as_ref(), *pass);
                if &got_hits != hits {
                    failures.push(format!("{}: hits {got_hits:?}, want {hits:?}", row.name));
                }
                got
            }
        };
        if got != row.want {
            failures.push(format!("{}: got {got:?}, want {:?}", row.name, row.want));
        }
    }
    assert!(failures.is_empty(), "{} of {} rows failed:\n{}", failures.len(), rows.len(), failures.join("\n"));
}
