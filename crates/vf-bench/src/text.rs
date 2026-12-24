//! The text layer over finished transcripts: does the learning loop help, and do the default rules?
use anyhow::{Result, anyhow};
use serde_json::Value;
use std::collections::HashMap;
use std::io::Write;
use vf_core::{DictionaryEntry, EntryId, EntrySource, EntryStatus, ReplacementRule, RulePhase};
use vf_text::{learn, replace, rules};

fn lines(path: &str) -> Result<Vec<Value>> {
    Ok(std::fs::read_to_string(path)?.lines().map(serde_json::from_str).collect::<Result<_, _>>()?)
}

fn text(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or_default().to_string()
}

/// The user corrects every transcript to the reference, in order, and says yes to every suggestion. Each later
/// transcript gets the rules learned so far.
pub fn learn(manifest: &str, runs: &str, rules_out: &str, out: &mut impl Write) -> Result<()> {
    let refs: HashMap<String, String> = lines(manifest)?.iter().map(|m| (text(m, "id"), text(m, "ref"))).collect();
    let (mut dict, mut known): (Vec<DictionaryEntry>, Vec<ReplacementRule>) = (vec![], vec![]);
    let mut hits: HashMap<i64, u32> = HashMap::new();
    for mut row in lines(runs)? {
        let want = refs.get(&text(&row, "id")).ok_or_else(|| anyhow!("no reference"))?;
        let (pasted, fired) = replace::apply(&text(&row, "text"), &known, None, RulePhase::PostStt);
        for id in fired {
            *hits.entry(id).or_default() += 1;
        }
        let ops = learn::align(&pasted, want);
        let got = learn::observe(&ops, &dict, &known, EntrySource::HistoryEdit, "2026-12-24T00:00:00Z");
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
            if r.status == EntryStatus::Candidate {
                r.status = EntryStatus::Active;
            }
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

/// Today's default text rules (fillers, spoken punctuation, "scratch that").
pub fn rules(runs: &str, out: &mut impl Write) -> Result<()> {
    let cfg = vf_core::Text::default();
    for mut row in lines(runs)? {
        row["text"] = rules::apply(&text(&row, "text"), &cfg).into();
        writeln!(out, "{row}")?;
    }
    Ok(())
}
