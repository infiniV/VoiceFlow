//! Command mode (F9): hold the command chord, speak an instruction, and the selection is rewritten by the
//! cleanup provider and pasted over itself. With no selection the instruction asks for new text.
//! The selection never reaches history: `raw` holds the instruction and `pasted` the result.

use crate::core::{Core, lock};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use vf_core::{AppId, DictationRecord, Input, Policy, RulePhase, SessionId};

/// Shown on the overlay when the command chord is used without a cleanup provider.
pub const NEEDS_PROVIDER: &str = "Command mode needs an AI provider";

#[derive(Debug, Clone, PartialEq)]
pub struct Ctx {
    pub selection: Option<String>,
}

/// Called when a session begins: if the command chord started it, reads the selection now, before the
/// overlay or the paste can change focus or PRIMARY.
pub fn capture(core: &Core) -> Option<Ctx> {
    // Headless never reads the desktop selection (it would be the operator's).
    capture_with(&core.command_next, || if crate::core::headless() { None } else { vf_output::read_selection() })
}

fn capture_with(flag: &AtomicBool, read: impl FnOnce() -> Option<String>) -> Option<Ctx> {
    if !flag.swap(false, Ordering::Relaxed) {
        return None;
    }
    let selection = read();
    log::info!("command session; selection {}", selection.as_ref().map_or(0, |s| s.chars().count()));
    Some(Ctx { selection })
}

/// Command sessions always go through `Cleaning`, whatever the cleanup toggle says.
pub fn apply_policy(pol: &mut Policy, command: bool) {
    if command {
        pol.cleanup = true;
    }
}

/// A command session without a usable provider fails at `SttDone` so the overlay shows [`NEEDS_PROVIDER`] and
/// nothing is sent or pasted.
pub fn gate(input: Input, command: bool, provider_ready: impl FnOnce() -> bool) -> Input {
    match input {
        Input::SttDone { s, ref text, .. } if command && !text.trim().is_empty() && !provider_ready() => {
            log::info!("command mode used without a cleanup provider");
            Input::SttFailed { s, error: NEEDS_PROVIDER.into() }
        }
        other => other,
    }
}

pub fn provider_ready(core: &Core) -> bool {
    core.settings().text.cleanup.provider.as_ref().is_some_and(|id| core.provider(id).is_some())
}

/// Runs the instruction against the selection and maps the outcome to the reducer's input. On failure with a
/// selection the session is cancelled so the selected text stays as it was; without one the spoken text is
/// delivered (`CleanupFailed`).
pub async fn run(
    core: &Core,
    s: SessionId,
    ctx: &Ctx,
    instruction: &str,
    app: Option<&AppId>,
    draft: &std::sync::Mutex<DictationRecord>,
    hits: &std::sync::Mutex<Vec<i64>>,
) -> Input {
    match edit(core, ctx, instruction, app, draft, hits).await {
        Ok(text) => Input::CleanupDone { s, text },
        Err(e) if ctx.selection.is_some() => {
            log::warn!("command failed, leaving the selection unchanged: {e:#}");
            Input::Cancel
        }
        Err(e) => {
            log::warn!("command failed, delivering the spoken text: {e:#}");
            Input::CleanupFailed { s }
        }
    }
}

async fn edit(
    core: &Core,
    ctx: &Ctx,
    instruction: &str,
    app: Option<&AppId>,
    draft: &std::sync::Mutex<DictationRecord>,
    hits: &std::sync::Mutex<Vec<i64>>,
) -> anyhow::Result<String> {
    let settings = core.settings();
    let c = &settings.text.cleanup;
    let id = c.provider.as_ref().ok_or_else(|| anyhow::anyhow!("no provider"))?;
    let provider = core.provider(id).ok_or_else(|| anyhow::anyhow!("unknown provider {}", id.0))?;
    let llm = vf_llm::generator(&provider, &c.model)?;
    let t = Instant::now();
    let edited = vf_llm::edit_selection(llm.as_ref(), ctx.selection.as_deref(), instruction).await?;
    let t_llm = t.elapsed().as_millis() as u64;
    // Learned spellings still win over the model's output.
    let rules = core.store.rules().unwrap_or_default();
    let (out, rule_hits) = vf_text::replace::apply(&edited, &rules, app, RulePhase::PostLlm);
    {
        let mut d = lock(draft);
        d.after_llm = Some(out.clone());
        d.t_llm_ms = Some(t_llm);
        d.llm_model =
            Some(if c.model.is_empty() { provider.default_model.clone().unwrap_or_default() } else { c.model.clone() });
    }
    lock(hits).extend(rule_hits);
    log::info!("command done: {} chars in {t_llm} ms", out.chars().count());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn capture_is_one_shot() {
        let flag = AtomicBool::new(true);
        let reads = Cell::new(0);
        let read = || {
            reads.set(reads.get() + 1);
            Some("selected text".to_string())
        };
        assert_eq!(capture_with(&flag, read), Some(Ctx { selection: Some("selected text".into()) }));
        assert!(!flag.load(Ordering::Relaxed));
        assert_eq!(capture_with(&flag, read), None);
        assert_eq!(reads.get(), 1, "the selection is read only for command sessions");
        flag.store(true, Ordering::Relaxed);
        assert_eq!(capture_with(&flag, || None), Some(Ctx { selection: None }));
    }

    #[test]
    fn policy_forces_cleanup_for_command_sessions() {
        let mut pol = Policy { cleanup: false, ..Policy::default() };
        apply_policy(&mut pol, false);
        assert!(!pol.cleanup);
        apply_policy(&mut pol, true);
        assert!(pol.cleanup);
        let (phase, effects) = vf_core::step(
            &vf_core::Phase::Transcribing { s: SessionId(1) },
            Input::SttDone { s: SessionId(1), text: "make it formal".into(), audio_ms: 2000 },
            &pol,
            SessionId(2),
            0,
        );
        assert!(matches!(phase, vf_core::Phase::Cleaning { .. }), "{phase:?}");
        assert!(effects.iter().any(|e| matches!(e, vf_core::Effect::Cleanup { .. })));
    }

    #[test]
    fn command_without_provider_fails_before_any_request() {
        let done = || Input::SttDone { s: SessionId(3), text: "make it formal".into(), audio_ms: 2000 };
        assert_eq!(gate(done(), true, || false), Input::SttFailed { s: SessionId(3), error: NEEDS_PROVIDER.into() });
        assert_eq!(gate(done(), true, || true), done());
        assert_eq!(gate(done(), false, || panic!("not asked for dictation sessions")), done());
        let blank = Input::SttDone { s: SessionId(3), text: " ".into(), audio_ms: 2000 };
        assert_eq!(gate(blank.clone(), true, || false), blank);
    }
}
