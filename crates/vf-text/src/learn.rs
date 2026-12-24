use crate::words;
use std::collections::HashSet;
use vf_core::{
    DictionaryEntry, EditOp, EntryId, EntryKind, EntrySource, EntryStatus, MatchMode, ReplacementRule, RulePhase,
};

const MAX_FROM_WORDS: usize = 4;
const MAX_TO_WORDS: usize = 4;
const MIN_LETTERS: usize = 3;
const SOUND_ALIKE: f32 = 0.5;

/// Word-level alignment of what was pasted against what the user kept.
///
/// Adjacent edits merge into one op, so "cooper net ease" → "Kubernetes" is a single `Sub`. `at` is the index of
/// the first pasted word the op touches. Punctuation hugging both ends of a `Sub` is trimmed unless the edit is
/// punctuation-only.
pub fn align(pasted: &str, fin: &str) -> Vec<EditOp> {
    let a: Vec<&str> = pasted.split_whitespace().collect();
    let b: Vec<&str> = fin.split_whitespace().collect();
    let pre = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suf = a[pre..].iter().rev().zip(b[pre..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (am, bm) = (&a[pre..a.len() - suf], &b[pre..b.len() - suf]);

    let w = bm.len() + 1;
    let mut d = vec![0u32; (am.len() + 1) * w];
    for i in 0..=am.len() {
        for j in 0..=bm.len() {
            d[i * w + j] = if i == 0 {
                j as u32
            } else if j == 0 {
                i as u32
            } else {
                let sub = d[(i - 1) * w + j - 1] + u32::from(am[i - 1] != bm[j - 1]);
                sub.min(d[(i - 1) * w + j] + 1).min(d[i * w + j - 1] + 1)
            };
        }
    }

    let mut steps: Vec<(Option<usize>, Option<usize>, bool)> = Vec::new();
    let (mut i, mut j) = (am.len(), bm.len());
    while i > 0 || j > 0 {
        let cur = d[i * w + j];
        if i > 0 && j > 0 && am[i - 1] == bm[j - 1] && cur == d[(i - 1) * w + j - 1] {
            steps.push((Some(i - 1), Some(j - 1), true));
            (i, j) = (i - 1, j - 1);
        } else if i > 0 && j > 0 && cur == d[(i - 1) * w + j - 1] + 1 {
            steps.push((Some(i - 1), Some(j - 1), false));
            (i, j) = (i - 1, j - 1);
        } else if i > 0 && cur == d[(i - 1) * w + j] + 1 {
            steps.push((Some(i - 1), None, false));
            i -= 1;
        } else {
            steps.push((None, Some(j - 1), false));
            j -= 1;
        }
    }
    steps.reverse();

    let mut ops = Vec::new();
    let mut from: Vec<&str> = Vec::new();
    let mut to: Vec<&str> = Vec::new();
    let mut at = pre;
    let mut consumed = pre;
    for (ai, bj, same) in steps {
        if same {
            flush(&mut ops, &mut from, &mut to, at);
            consumed += 1;
            at = consumed;
            continue;
        }
        if let Some(ai) = ai {
            from.push(am[ai]);
            consumed += 1;
        }
        if let Some(bj) = bj {
            to.push(bm[bj]);
        }
    }
    flush(&mut ops, &mut from, &mut to, at);
    ops
}

fn flush(ops: &mut Vec<EditOp>, from: &mut Vec<&str>, to: &mut Vec<&str>, at: usize) {
    let at = at as u32;
    match (from.is_empty(), to.is_empty()) {
        (true, true) => return,
        (false, true) => ops.push(EditOp::Del { from: from.join(" "), at }),
        (true, false) => ops.push(EditOp::Ins { to: to.join(" "), at }),
        (false, false) => {
            let (f, t) = (from.join(" "), to.join(" "));
            let (cf, ct) = (core(&f), core(&t));
            let (from, to) = if cf.is_empty() || ct.is_empty() || cf == ct {
                (f.clone(), t.clone())
            } else {
                (cf.to_string(), ct.to_string())
            };
            ops.push(EditOp::Sub { from, to, at });
        }
    }
    from.clear();
    to.clear();
}

fn core(s: &str) -> &str {
    s.trim_matches(|c: char| !c.is_alphanumeric())
}

/// What one correction changes in the dictionary. Entries and rules with id 0 are new.
///
/// A new rule's `entry` is `Some(EntryId(0))` when it belongs to a new entry: the one in `entries` whose `term`
/// equals the rule's `replace`. Insert entries first, then rules with that id filled in.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Learned {
    pub entries: Vec<DictionaryEntry>,
    pub rules: Vec<ReplacementRule>,
    /// Entries that became `Active` with this correction.
    pub promoted: Vec<DictionaryEntry>,
}

/// Promotion per CONTRACTS §3.8: a (heard, fixed) pair becomes `Active` after 2 occurrences, or 1 when
/// `confirmed`.
///
/// Each learnable `Sub` (at most 4 words each side, at least 3 letters, sounds alike, not a sentence-case or
/// punctuation-only change) upserts an entry for the fixed term and a `WordCi` rule heard → fixed with phase `Both`,
/// so it runs after STT and again after the LLM. The second occurrence of a pair is an existing non-rejected rule.
/// History edits and fix-last are explicit corrections: pass `confirmed = true` for them so one edit activates the
/// rule on the next dictation. Rejected rules and entries are never revived. Editing a learned spelling back
/// (fixed → heard) rejects that rule. Activating heard → fixed rejects other rules for the same heard form.
pub fn observe(
    ops: &[EditOp],
    dictionary: &[DictionaryEntry],
    rules: &[ReplacementRule],
    via: EntrySource,
    confirmed: bool,
    now: &str,
) -> Learned {
    let mut st = State { dictionary, rules, entries: Vec::new(), touched_rules: Vec::new() };
    let mut seen: HashSet<(String, String)> = HashSet::new();
    for op in ops {
        let EditOp::Sub { from, to, .. } = op else { continue };
        let (from, to) = (core(from), core(to));
        if !learnable(from, to) || !seen.insert((from.to_lowercase(), to.to_string())) {
            continue;
        }
        if st.revert(from, to) {
            continue;
        }

        let rule = st.rule(|r| r.replace == to && r.pattern.to_lowercase() == from.to_lowercase());
        if rule.is_some_and(|r| st.touched_rules[r].status == EntryStatus::Rejected) {
            continue;
        }
        let entry = st.entry(|e| e.term == to && e.kind != EntryKind::Snippet);
        if entry.is_some_and(|e| st.entries[e].0.status == EntryStatus::Rejected) {
            continue;
        }
        let activate = confirmed || rule.is_some();

        let e = entry.unwrap_or_else(|| {
            st.entries.push((
                DictionaryEntry {
                    id: EntryId(0),
                    term: to.to_string(),
                    heard_as: Vec::new(),
                    kind: EntryKind::Replacement,
                    expansion: None,
                    apps: Vec::new(),
                    source: via,
                    status: EntryStatus::Candidate,
                    stt_bias: true,
                    case_sensitive: false,
                    hits: 0,
                    misses: 0,
                    created_at: now.to_string(),
                    last_used_at: None,
                },
                None,
            ));
            st.entries.len() - 1
        });
        let entry_id = st.entries[e].0.id;
        {
            let entry = &mut st.entries[e].0;
            if !entry.heard_as.iter().any(|h| h.to_lowercase() == from.to_lowercase()) {
                entry.heard_as.push(from.to_string());
            }
            entry.misses += 1;
            entry.last_used_at = Some(now.to_string());
            if activate {
                entry.status = EntryStatus::Active;
            }
        }

        let r = rule.unwrap_or_else(|| {
            st.touched_rules.push(ReplacementRule {
                id: 0,
                entry: Some(entry_id),
                pattern: from.to_string(),
                mode: MatchMode::WordCi,
                replace: to.to_string(),
                apps: Vec::new(),
                priority: 0,
                phase: RulePhase::Both,
                status: EntryStatus::Candidate,
                hit_count: 0,
                last_hit_at: None,
            });
            st.touched_rules.len() - 1
        });
        if activate {
            st.touched_rules[r].status = EntryStatus::Active;
            let lower = from.to_lowercase();
            st.each_rule(|rule| {
                rule.pattern.to_lowercase() == lower && rule.replace != to && rule.status != EntryStatus::Rejected
            })
            .into_iter()
            .for_each(|i| st.touched_rules[i].status = EntryStatus::Rejected);
        }
    }

    let promoted = st
        .entries
        .iter()
        .filter(|(e, before)| e.status == EntryStatus::Active && *before != Some(EntryStatus::Active))
        .map(|(e, _)| e.clone())
        .collect();
    let entries =
        st.entries.into_iter().map(|(e, _)| e).filter(|e| e.id.0 == 0 || !dictionary.iter().any(|d| d == e)).collect();
    let rules = st.touched_rules.into_iter().filter(|r| r.id == 0 || !rules.iter().any(|o| o == r)).collect();
    Learned { entries, rules, promoted }
}

/// Working copies of the entries and rules one `observe` call touches. Each entry keeps its status before the call.
struct State<'a> {
    dictionary: &'a [DictionaryEntry],
    rules: &'a [ReplacementRule],
    entries: Vec<(DictionaryEntry, Option<EntryStatus>)>,
    touched_rules: Vec<ReplacementRule>,
}

impl State<'_> {
    fn entry(&mut self, pred: impl Fn(&DictionaryEntry) -> bool) -> Option<usize> {
        if let Some(i) = self.entries.iter().position(|(e, _)| pred(e)) {
            return Some(i);
        }
        let e = self.dictionary.iter().find(|e| pred(e))?;
        self.entries.push((e.clone(), Some(e.status)));
        Some(self.entries.len() - 1)
    }

    fn rule(&mut self, pred: impl Fn(&ReplacementRule) -> bool) -> Option<usize> {
        self.each_rule(pred).into_iter().next()
    }

    /// Indexes into `touched_rules` of every rule matching `pred`, copying untouched ones in.
    fn each_rule(&mut self, pred: impl Fn(&ReplacementRule) -> bool) -> Vec<usize> {
        let mut out: Vec<usize> =
            self.touched_rules.iter().enumerate().filter(|(_, r)| pred(r)).map(|(i, _)| i).collect();
        for r in self.rules.iter().filter(|r| pred(r)) {
            let fresh = r.id == 0 || !self.touched_rules.iter().any(|t| t.id == r.id);
            if fresh {
                self.touched_rules.push(r.clone());
                out.push(self.touched_rules.len() - 1);
            }
        }
        out
    }

    /// The user edited a learned spelling back: reject the rule heard → fixed, and its learned entry when no other
    /// active rule produces that term.
    fn revert(&mut self, from: &str, to: &str) -> bool {
        let lower = to.to_lowercase();
        let hits = self
            .each_rule(|r| r.replace == from && r.pattern.to_lowercase() == lower && r.status != EntryStatus::Rejected);
        if hits.is_empty() {
            return false;
        }
        for &i in &hits {
            self.touched_rules[i].status = EntryStatus::Rejected;
        }
        let untouched = self.rules.iter().filter(|r| !self.touched_rules.iter().any(|t| t.id == r.id));
        let still_active =
            self.touched_rules.iter().chain(untouched).any(|r| r.replace == from && r.status == EntryStatus::Active);
        if !still_active && let Some(e) = self.entry(|e| e.term == from && e.source != EntrySource::Manual) {
            self.entries[e].0.status = EntryStatus::Rejected;
        }
        true
    }
}

fn learnable(from: &str, to: &str) -> bool {
    if from.is_empty() || to.is_empty() || from == to {
        return false;
    }
    if from.split_whitespace().count() > MAX_FROM_WORDS || to.split_whitespace().count() > MAX_TO_WORDS {
        return false;
    }
    let (lf, lt) = (words::letters(from), words::letters(to));
    if lf.chars().count() < MIN_LETTERS || lt.chars().count() < MIN_LETTERS {
        return false;
    }
    if from.to_lowercase() == to.to_lowercase() {
        let (mut a, mut b) = (from.chars(), to.chars());
        a.next();
        b.next();
        return a.as_str() != b.as_str();
    }
    if lf == lt {
        return true;
    }
    words::ratio(&words::phonetic(&lf), &words::phonetic(&lt)) <= SOUND_ALIKE || words::ratio(&lf, &lt) <= SOUND_ALIKE
}
