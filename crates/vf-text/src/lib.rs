//! Text rules, learned replacements, vocabulary selection, the correction aligner, promotion and metrics.
//!
//! Pipeline order for the runtime: `rules::apply`, then `replace::apply(.., PostStt)`, then the LLM, then
//! `replace::apply(.., PostLlm)`.

mod everyday;
pub mod learn;
pub mod metrics;
pub mod replace;
pub mod rules;
pub mod vocab;
mod words;

pub use everyday::everyday;
