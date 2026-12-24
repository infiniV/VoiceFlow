//! The text layer over finished transcripts: does the learning loop help, and does fuzzy vocabulary matching?
use anyhow::{Result, anyhow};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use vf_core::{DictionaryEntry, EditOp, EntryId, EntrySource, EntryStatus, MatchMode, ReplacementRule, RulePhase};
use vf_text::{learn, replace, rules};

fn lines(path: &str) -> Result<Vec<Value>> {
    Ok(std::fs::read_to_string(path)?.lines().map(serde_json::from_str).collect::<Result<_, _>>()?)
}

fn text(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or_default().to_string()
}

/// The user corrects every transcript to the reference, in order; each later transcript gets the rules learned so far.
///
/// With `common` (a list of everyday words), an edit teaches a rule only when its result holds a word that is not on
/// the list and its source is not a single everyday word: "infinitive" stays a word, "cooper net ease" does not.
pub fn learn(manifest: &str, runs: &str, rules_out: &str, common: Option<&str>, out: &mut impl Write) -> Result<()> {
    let common: Option<HashSet<String>> = match common {
        Some(p) => Some(std::fs::read_to_string(p)?.lines().map(str::to_lowercase).collect()),
        None => None,
    };
    let everyday = |list: &HashSet<String>, w: &str| {
        list.contains(&w.trim_matches(|c: char| !c.is_alphanumeric()).replace('\u{2019}', "'").to_lowercase())
    };
    let refs: HashMap<String, String> = lines(manifest)?.iter().map(|m| (text(m, "id"), text(m, "ref"))).collect();
    let (mut dict, mut known): (Vec<DictionaryEntry>, Vec<ReplacementRule>) = (vec![], vec![]);
    let mut hits: HashMap<i64, u32> = HashMap::new();
    for mut row in lines(runs)? {
        let want = refs.get(&text(&row, "id")).ok_or_else(|| anyhow!("no reference"))?;
        let (pasted, fired) = replace::apply(&text(&row, "text"), &known, None, RulePhase::PostStt);
        for id in fired {
            *hits.entry(id).or_default() += 1;
        }
        let mut ops = learn::align(&pasted, want);
        if let Some(list) = &common {
            ops.retain(|op| {
                let EditOp::Sub { from, to, .. } = op else { return false };
                let from: Vec<&str> = from.split_whitespace().collect();
                to.split_whitespace().any(|w| !everyday(list, w)) && !(from.len() == 1 && everyday(list, from[0]))
            });
        }
        let got = learn::observe(&ops, &dict, &known, EntrySource::HistoryEdit, true, "2026-12-24T00:00:00Z");
        for mut e in got.entries {
            match dict.iter_mut().find(|d| d.id == e.id && e.id.0 != 0) {
                Some(d) => *d = e,
                None => {
                    e.id = EntryId(dict.len() as i64 + 1);
                    dict.push(e);
                }
            }
        }
        for mut r in got.rules {
            match known.iter_mut().find(|k| k.id == r.id && r.id != 0) {
                Some(k) => *k = r,
                None => {
                    r.id = known.len() as i64 + 1;
                    known.push(r);
                }
            }
        }
        row["text"] = pasted.into();
        writeln!(out, "{row}")?;
    }
    let mut f = std::fs::File::create(rules_out)?;
    for r in &known {
        let n = hits.get(&r.id).copied().unwrap_or(0);
        writeln!(f, "{}\t{}\t{:?}\t{n}", r.pattern, r.replace, r.status)?;
    }
    Ok(())
}

/// Every vocabulary term as an active fuzzy rule, the way `MatchMode::Fuzzy` would apply it.
pub fn fuzzy(vocab: &str, runs: &str, out: &mut impl Write) -> Result<()> {
    let known: Vec<ReplacementRule> = std::fs::read_to_string(vocab)?
        .lines()
        .filter(|l| !l.trim().is_empty())
        .enumerate()
        .map(|(i, t)| ReplacementRule {
            id: i as i64 + 1,
            entry: None,
            pattern: t.trim().into(),
            mode: MatchMode::Fuzzy,
            replace: t.trim().into(),
            apps: vec![],
            priority: 0,
            phase: RulePhase::Both,
            status: EntryStatus::Active,
            hit_count: 0,
            last_hit_at: None,
        })
        .collect();
    for mut row in lines(runs)? {
        row["text"] = replace::apply(&text(&row, "text"), &known, None, RulePhase::PostStt).0.into();
        writeln!(out, "{row}")?;
    }
    Ok(())
}

/// Today's default text rules (fillers, spoken punctuation, "scratch that").
pub fn rules(runs: &str, out: &mut impl Write) -> Result<()> {
    let cfg = vf_core::Text::default();
    for mut row in lines(runs)? {
        row["text"] = rules::apply(&text(&row, "text"), &cfg).into();
        writeln!(out, "{row}")?;
    }
    Ok(())
}
