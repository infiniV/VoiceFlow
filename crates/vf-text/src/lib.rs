#![allow(unused_variables, dead_code)] // W0 stub: U1.text removes this.
//! Text rules, learned replacements, vocabulary selection, the correction aligner, promotion and metrics.

pub mod rules {
    /// Fillers, spoken punctuation ("comma", "new line"), "scratch that", spacing.
    pub fn apply(text: &str, cfg: &vf_core::Text) -> String {
        todo!()
    }
}

pub mod replace {
    use vf_core::{AppId, ReplacementRule, RulePhase};

    /// Applies active rules for `app` that run in `pass` (`PostStt` or `PostLlm`). Returns the text and the ids
    /// of the rules that hit.
    pub fn apply(text: &str, rules: &[ReplacementRule], app: Option<&AppId>, pass: RulePhase) -> (String, Vec<i64>) {
        todo!()
    }
}

pub mod vocab {
    use vf_core::{AppId, DictionaryEntry};

    /// Up to `n` active vocab terms with `stt_bias`, scoped to `app` first.
    pub fn select(entries: &[DictionaryEntry], app: Option<&AppId>, n: usize) -> Vec<String> {
        todo!()
    }
}

pub mod learn {
    use vf_core::{DictionaryEntry, EditOp, EntrySource, ReplacementRule};

    /// Word-level alignment of what was pasted against what the user kept.
    pub fn align(pasted: &str, fin: &str) -> Vec<EditOp> {
        todo!()
    }

    /// What one correction changes in the dictionary. Entries and rules with id 0 are new.
    #[derive(Debug, Clone, Default, PartialEq)]
    pub struct Learned {
        pub entries: Vec<DictionaryEntry>,
        pub rules: Vec<ReplacementRule>,
        /// Entries that became `Active` with this correction.
        pub promoted: Vec<DictionaryEntry>,
    }

    /// Promotion per CONTRACTS §3.8: a (heard, fixed) pair becomes `Active` after 2 occurrences, or 1 when
    /// `confirmed`.
    pub fn observe(
        ops: &[EditOp],
        dictionary: &[DictionaryEntry],
        rules: &[ReplacementRule],
        via: EntrySource,
        confirmed: bool,
        now: &str,
    ) -> Learned {
        todo!()
    }
}

pub mod metrics {
    use vf_core::CorrectionEvent;

    /// Word edits divided by pasted words.
    pub fn edit_rate(pasted: &str, fin: &str) -> f32 {
        todo!()
    }

    /// Share of dictations with an edit rate of zero.
    pub fn zero_edit_rate(edit_rates: &[f32]) -> f32 {
        todo!()
    }

    /// Share of corrections that repeat a substitution already corrected before.
    pub fn repeat_error_rate(corrections: &[CorrectionEvent]) -> f32 {
        todo!()
    }
}
