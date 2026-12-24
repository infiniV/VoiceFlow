//! Audio to text: while the user talks, again from the file, and the rules and cleanup after it.

use crate::core::{Core, now_iso};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use tokio::sync::{Mutex, mpsc};
use tokio::task::JoinHandle;
use vf_core::{
    AppId, Channel, ComputePref, DictationId, DictationRecord, Kept, Language, ModelId, Outcome, RulePhase, SessionId,
    Settings, SpeechEngine, SttOptions, SttResult,
};
use vf_stt::Supervisor;

/// The transcript the dictation worker builds while the user talks.
pub struct Live {
    cancelled: Arc<AtomicBool>,
    pub task: JoinHandle<anyhow::Result<SttResult>>,
}

impl Live {
    /// The task is told, never aborted: dropping it halfway through a request would leave its answer for the next take.
    pub fn cancel(self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

pub fn live(
    core: Arc<Core>,
    s: SessionId,
    model: ModelId,
    compute: ComputePref,
    opts: SttOptions,
    mut audio: mpsc::UnboundedReceiver<Vec<f32>>,
) -> Live {
    let cancelled = Arc::new(AtomicBool::new(false));
    let stop = cancelled.clone();
    let task = tokio::spawn(async move {
        // The worker holds one session. A take that starts while the last one is still being decoded waits here, and
        // its audio waits in the channel.
        let _turn = core.live_turn.lock().await;
        let stopped = || stop.load(Ordering::Acquire);
        if stopped() {
            anyhow::bail!("cancelled");
        }
        if !core.load_model(&core.stt, &model, compute).await? {
            return Err(Retry::ModelMissing(model).into());
        }
        core.stt.begin(s, opts).await?;
        while let Some(pcm) = audio.recv().await {
            if stopped() {
                break;
            }
            core.stt.push(s, pcm).await?;
        }
        if stopped() {
            core.stt.cancel(s).await;
            anyhow::bail!("cancelled");
        }
        core.stt.finish(s).await
    });
    Live { cancelled, task }
}

/// A speech worker for second tries. It runs only while there is one, so a hung dictation worker or a meeting that is
/// being transcribed never blocks it.
pub struct Redo {
    engine: Supervisor,
    turn: Mutex<()>,
}

impl Redo {
    pub fn new(exe: std::path::PathBuf) -> Redo {
        Redo { engine: Supervisor::new(exe), turn: Mutex::new(()) }
    }
}

pub async fn redo(
    core: &Core,
    wav: &Path,
    model: &ModelId,
    compute: ComputePref,
    opts: SttOptions,
) -> anyhow::Result<SttResult> {
    let _turn = core.redo.turn.lock().await;
    let engine = &core.redo.engine;
    let result = match core.load_model(engine, model, compute).await {
        Ok(true) => file(engine, wav, opts).await,
        Ok(false) => Err(Retry::ModelMissing(model.clone()).into()),
        Err(e) => Err(e),
    };
    engine.unload().await;
    result
}

/// Decodes the whole file. The dictation worker does it when it has the take's model loaded.
pub async fn ungated(
    core: &Core,
    wav: &Path,
    model: &ModelId,
    compute: ComputePref,
    opts: SttOptions,
) -> anyhow::Result<SttResult> {
    let opts = SttOptions { no_vad: true, ..opts };
    if core.stt.info().is_some_and(|i| i.model == *model) {
        return file(&core.stt, wav, opts).await;
    }
    redo(core, wav, model, compute, opts).await
}

async fn file(engine: &Supervisor, wav: &Path, opts: SttOptions) -> anyhow::Result<SttResult> {
    let (progress, _) = mpsc::channel(1);
    engine.transcribe_file(wav, Channel::Mono, opts, progress).await
}

/// The text after rules, and the replacement rules that were used.
pub fn after_rules(core: &Core, settings: &Settings, app: Option<&AppId>, raw: &str) -> (String, Vec<i64>) {
    let text = vf_text::rules::apply(raw, &settings.text);
    vf_text::replace::apply(&text, &core.store.rules().unwrap_or_default(), app, RulePhase::PostStt)
}

pub struct Polished {
    pub text: String,
    pub hits: Vec<i64>,
    pub model: String,
    pub took_ms: u64,
}

/// AI cleanup, then the rules again so it cannot undo a learned spelling.
pub async fn polish(
    core: &Core,
    settings: &Settings,
    app: Option<&AppId>,
    vocabulary: Vec<String>,
    text: &str,
) -> anyhow::Result<Polished> {
    let c = &settings.text.cleanup;
    let id = c.provider.as_ref().ok_or_else(|| anyhow::anyhow!("no cleanup provider"))?;
    let provider = core.provider(id).ok_or_else(|| anyhow::anyhow!("unknown provider {}", id.0))?;
    let llm = vf_llm::generator(&provider, &c.model)?;
    let over = app.and_then(|a| settings.output.per_app.iter().find(|o| o.app.0.eq_ignore_ascii_case(&a.0)));
    let style = over.and_then(|o| o.style).unwrap_or(c.style);
    let ctx = vf_llm::CleanupCtx { style, app: app.cloned(), vocabulary, instruction: c.instruction.clone() };
    let t = Instant::now();
    let cleaned = vf_llm::cleanup(llm.as_ref(), text, &ctx).await?;
    let took_ms = t.elapsed().as_millis() as u64;
    let rules = core.store.rules().unwrap_or_default();
    let (text, hits) = vf_text::replace::apply(&cleaned, &rules, app, RulePhase::PostLlm);
    let model = if c.model.is_empty() { provider.default_model.clone().unwrap_or_default() } else { c.model.clone() };
    Ok(Polished { text, hits, model, took_ms })
}

/// Why a take could not be tried again; the command maps these to error codes.
#[derive(Debug)]
pub enum Retry {
    NotFound,
    Running,
    NoAudio,
    NoWords,
    ModelMissing(ModelId),
}

impl std::fmt::Display for Retry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Retry::NotFound => write!(f, "dictation not found"),
            Retry::Running => write!(f, "this dictation is still running"),
            Retry::NoAudio => write!(f, "this dictation has no saved audio"),
            Retry::NoWords => write!(f, "no words found in this dictation"),
            Retry::ModelMissing(m) => write!(f, "model {} is not downloaded", m.0),
        }
    }
}

impl std::error::Error for Retry {}

/// Transcribes a take's audio again, all of it, in the language it was spoken in. A take that has no text keeps this
/// one; the text of any other take is only returned. Never pasted.
pub async fn retry(core: &Core, id: DictationId, model: Option<ModelId>) -> anyhow::Result<String> {
    let mut rec = core.store.dictation(id)?.ok_or(Retry::NotFound)?;
    if rec.outcome.is_none() {
        return Err(Retry::Running.into());
    }
    let wav = core.store.dictation_audio(id)?.filter(|p| p.is_file()).ok_or(Retry::NoAudio)?;
    let s = core.settings();
    let model = model.unwrap_or(s.stt.model.clone());
    let opts = SttOptions { no_vad: true, ..options(core, &rec, &s) };
    let r = redo(core, &wav, &model, s.stt.compute, opts).await?;
    let (text, _) = after_rules(core, &s, rec.app.as_ref(), &r.text);
    log::info!("dictation {} tried again with {}: {} chars", id.0, model.0, text.chars().count());
    if text.trim().is_empty() {
        return Err(Retry::NoWords.into());
    }
    if rec.pasted.is_empty() {
        rec.stt_model = model;
        rec.t_stt_ms = r.timings.decode_ms;
        rec.ended_at.get_or_insert_with(now_iso);
        set_text(&mut rec, &r.text, &text);
        rec.outcome = Some(Outcome::Kept { why: Kept::Retry });
        core.store.finish_take(&rec)?;
    }
    Ok(text)
}

/// `pasted` is the text a take ended with, also when it only went to history.
pub fn set_text(rec: &mut DictationRecord, raw: &str, text: &str) {
    rec.raw = raw.trim().to_string();
    rec.after_rules = text.to_string();
    rec.pasted = text.to_string();
}

pub fn options(core: &Core, rec: &DictationRecord, s: &Settings) -> SttOptions {
    let spoken: Option<Language> = rec.id.and_then(|id| core.store.take_language(id).ok().flatten());
    SttOptions { language: spoken.unwrap_or(s.stt.language.clone()), ..Default::default() }
}
