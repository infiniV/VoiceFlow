use crate::{everyday, words};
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
/// equals the rule's `replace`. `Store::save_learned` fills the ids in.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Learned {
    pub entries: Vec<DictionaryEntry>,
    pub rules: Vec<ReplacementRule>,
    /// The (heard, fixed) pairs to ask the user about: new ones, and ones still waiting for an answer.
    pub asked: Vec<(String, String)>,
}

/// Turns the word swaps in one correction into suggestions. Nothing here ever makes a rule active: only the user's
/// yes does (`Store::answer_suggestion`), however often the same fix is made.
///
/// Each learnable `Sub` (at most 4 words each side, at least 3 letters, sounds alike, not a sentence-case or
/// punctuation-only change, no everyday words) adds a `Candidate` rule heard → fixed with phase `Both`, so once accepted it runs after
/// STT and again after the LLM. A term that is not in the dictionary yet gets a `Candidate` entry. On an `Active`
/// entry the heard form stays out of `heard_as` until the user accepts it. A refused pair is never asked about
/// again. Editing a learned spelling back (fixed → heard) rejects that rule.
pub fn observe(
    ops: &[EditOp],
    dictionary: &[DictionaryEntry],
    rules: &[ReplacementRule],
    via: EntrySource,
    now: &str,
) -> Learned {
    let mut st = State { dictionary, rules, entries: Vec::new(), touched_rules: Vec::new() };
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut asked = Vec::new();
    for op in ops {
        let EditOp::Sub { from, to, .. } = op else { continue };
        let (from, to) = (core(from), core(to));
        if !learnable(from, to) || !seen.insert((from.to_lowercase(), to.to_string())) {
            continue;
        }
        if st.revert(from, to) || !everyday::worth_learning(from, to) {
            continue;
        }

        let rule = st
            .rule(|r| r.replace == to && r.pattern.to_lowercase() == from.to_lowercase())
            .map(|r| (st.touched_rules[r].status, st.touched_rules[r].pattern.clone()));
        if matches!(rule, Some((EntryStatus::Rejected, _))) {
            continue;
        }

        let e = st.entry(|e| e.term == to && e.kind != EntryKind::Snippet).unwrap_or_else(|| {
            st.entries.push(DictionaryEntry {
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
            });
            st.entries.len() - 1
        });
        let entry = &mut st.entries[e];
        entry.misses += 1;
        entry.last_used_at = Some(now.to_string());

        match rule {
            Some((EntryStatus::Candidate, pattern)) => asked.push((pattern, to.to_string())),
            Some(_) => {}
            None => {
                if entry.status == EntryStatus::Rejected {
                    entry.status = EntryStatus::Candidate;
                    entry.heard_as.clear();
                }
                if entry.status == EntryStatus::Candidate {
                    entry.heard_as.push(from.to_string());
                }
                let entry = Some(entry.id);
                st.touched_rules.push(ReplacementRule {
                    id: 0,
                    entry,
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
                asked.push((from.to_string(), to.to_string()));
            }
        }
    }

    let entries = st.entries.into_iter().filter(|e| e.id.0 == 0 || !dictionary.contains(e)).collect();
    let rules = st.touched_rules.into_iter().filter(|r| r.id == 0 || !rules.contains(r)).collect();
    Learned { entries, rules, asked }
}

/// Working copies of the entries and rules one `observe` call touches.
struct State<'a> {
    dictionary: &'a [DictionaryEntry],
    rules: &'a [ReplacementRule],
    entries: Vec<DictionaryEntry>,
    touched_rules: Vec<ReplacementRule>,
}

impl State<'_> {
    fn entry(&mut self, pred: impl Fn(&DictionaryEntry) -> bool) -> Option<usize> {
        if let Some(i) = self.entries.iter().position(&pred) {
            return Some(i);
        }
        let e = self.dictionary.iter().find(|e| pred(e))?;
        self.entries.push(e.clone());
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

    /// The user edited a learned spelling back: reject the rule heard → fixed and take the heard form off its entry.
    /// A learned entry with nothing left to replace is rejected too.
    fn revert(&mut self, from: &str, to: &str) -> bool {
        let heard = to.to_lowercase();
        let hits = self
            .each_rule(|r| r.replace == from && r.pattern.to_lowercase() == heard && r.status != EntryStatus::Rejected);
        if hits.is_empty() {
            return false;
        }
        for &i in &hits {
            self.touched_rules[i].status = EntryStatus::Rejected;
        }
        let untouched = self.rules.iter().filter(|r| !self.touched_rules.iter().any(|t| t.id == r.id));
        let left: Vec<(EntryStatus, String)> = self
            .touched_rules
            .iter()
            .chain(untouched)
            .filter(|r| r.replace == from && r.status != EntryStatus::Rejected)
            .map(|r| (r.status, r.pattern.clone()))
            .collect();
        let Some(e) = self.entry(|e| e.term == from && e.kind != EntryKind::Snippet) else { return true };
        let entry = &mut self.entries[e];
        if entry.source == EntrySource::Manual || left.iter().any(|(s, _)| *s == EntryStatus::Active) {
            entry.heard_as.retain(|h| h.to_lowercase() != heard);
        } else if left.is_empty() {
            entry.status = EntryStatus::Rejected;
        } else {
            entry.status = EntryStatus::Candidate;
            entry.heard_as = left.into_iter().map(|(_, p)| p).collect();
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
