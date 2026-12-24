//! Audio to text: while the user talks, again from the file, and the rules and cleanup after it.

use super::audio::Heard;
use crate::core::{Core, now_iso};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use tokio::sync::{Mutex, mpsc};
use tokio::task::JoinHandle;
use vf_core::{
    AppId, Channel, ComputePref, DictationId, DictationRecord, Kept, Language, ModelId, Outcome, Pause, Provider,
    RulePhase, SessionId, Settings, SpeechEngine, SttOptions, SttResult, TimedText,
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

/// `text` with the file names of the project it goes to. Never waits: names that are not read yet are not used. What the
/// rules in `hits` wrote stays as it is.
pub fn with_names(core: &Core, names: &vf_context::Found, hits: &[i64], text: String) -> String {
    let Some(names) = names.now() else { return text };
    let rules = if hits.is_empty() { Vec::new() } else { core.store.rules().unwrap_or_default() };
    let keep: Vec<&str> = rules.iter().filter(|r| hits.contains(&r.id)).map(|r| r.replace.as_str()).collect();
    let t = Instant::now();
    let (text, written) = names.apply(&text, &keep);
    log::info!("file names: wrote {written} of {} in {} us", names.len(), t.elapsed().as_micros());
    text
}

pub struct Polished {
    pub text: String,
    pub hits: Vec<i64>,
    pub model: String,
    pub took_ms: u64,
}

/// Cleanup that failed before anything was sent.
#[derive(Debug)]
pub struct NotSent(anyhow::Error);

impl std::fmt::Display for NotSent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:#}", self.0)
    }
}

impl std::error::Error for NotSent {}

/// The service that rewrites dictations, or why there is none now.
pub fn service(core: &Core, settings: &Settings) -> Result<Provider, NotSent> {
    vf_net::allowed().map_err(|e| NotSent(e.into()))?;
    let id = settings.text.cleanup.provider.as_ref().ok_or_else(|| NotSent(anyhow::anyhow!("no cleanup provider")))?;
    core.provider(id).ok_or_else(|| NotSent(anyhow::anyhow!("unknown provider {}", id.0)))
}

/// AI cleanup, then the rules again so it cannot undo a learned spelling.
pub async fn polish(
    core: &Core,
    settings: &Settings,
    provider: &Provider,
    app: Option<&AppId>,
    vocabulary: Vec<String>,
    text: &str,
) -> anyhow::Result<Polished> {
    let c = &settings.text.cleanup;
    let llm = vf_llm::generator(provider, &c.model).map_err(NotSent)?;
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
        let quiet = listen(&wav).await?.quiet();
        rec.stt_model = model;
        rec.t_stt_ms = r.timings.decode_ms;
        rec.ended_at.get_or_insert_with(now_iso);
        set_text(&mut rec, &r, &text, &quiet);
        rec.outcome = Some(Outcome::Kept { why: Kept::Retry });
        core.store.finish_take(&rec)?;
    }
    Ok(text)
}

/// Judges a saved recording by its loudness.
pub async fn listen(wav: &Path) -> anyhow::Result<Heard> {
    let wav = wav.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let pcm = vf_stt::worker::read_wav(&wav, Channel::Mono).map_err(|e| anyhow::anyhow!(e.message))?;
        let mut heard = Heard::default();
        heard.feed(&pcm);
        Ok(heard)
    })
    .await?
}

/// A paragraph is at least this long, so a halting speaker does not get one per phrase.
const PARAGRAPH_MS: u64 = 8_000;
/// The speech worker cuts a little after the voice stops, and may start a segment a little early.
const SLACK_MS: u64 = 300;

/// The pauses whose place in the text is known: where a segment of the transcript ends in one of the `quiet` stretches
/// of the audio. The worker also cuts long speech where nobody paused, and a cut alone is not a pause.
fn pauses(segments: &[TimedText], quiet: &[(u64, u64)]) -> Vec<Pause> {
    let (mut out, mut word, mut began) = (Vec::new(), 0, 0);
    for (seg, next) in segments.iter().zip(segments.iter().skip(1)) {
        word += seg.text.split_whitespace().count() as u32;
        let (from, to) = (seg.end_ms.saturating_sub(SLACK_MS), next.start_ms.max(seg.end_ms) + SLACK_MS);
        let Some(&(_, at_ms)) = quiet.iter().find(|(a, b)| *a < to && *b > from) else { continue };
        if at_ms >= began + PARAGRAPH_MS {
            out.push(Pause { word, at_ms });
            began = at_ms;
        }
    }
    out
}

/// `pasted` is the text a take ended with, also when it only went to history. `quiet` is `Heard::quiet` of its audio.
pub fn set_text(rec: &mut DictationRecord, r: &SttResult, text: &str, quiet: &[(u64, u64)]) {
    rec.raw = r.text.trim().to_string();
    // The pauses count words, so they mean something only if the segments are the text.
    let words: usize = r.segments.iter().map(|s| s.text.split_whitespace().count()).sum();
    let same = words == rec.raw.split_whitespace().count();
    rec.pauses = if same { pauses(&r.segments, quiet) } else { Vec::new() };
    rec.after_rules = text.to_string();
    rec.pasted = text.to_string();
}

pub fn options(core: &Core, rec: &DictationRecord, s: &Settings) -> SttOptions {
    let spoken: Option<Language> = rec.id.and_then(|id| core.store.take_language(id).ok().flatten());
    SttOptions { language: spoken.unwrap_or(s.stt.language.clone()), ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(start_ms: u64, end_ms: u64, text: &str) -> TimedText {
        TimedText { start_ms, end_ms, text: text.into() }
    }

    fn at(p: &[Pause]) -> Vec<(u32, u64)> {
        p.iter().map(|p| (p.word, p.at_ms)).collect()
    }

    #[test]
    fn a_paragraph_starts_where_a_segment_ends_in_a_pause() {
        // The worker cuts 150 ms after the voice stops, and the next segment starts there.
        let segments = [seg(0, 12_150, "one two three"), seg(12_150, 30_150, "four five"), seg(30_150, 41_000, "six")];
        assert_eq!(at(&pauses(&segments, &[(12_000, 13_500), (30_000, 30_900)])), [(3, 13_500), (5, 30_900)]);
        // Long speech is also cut where nobody paused, and a pause inside a segment has no known place in the text.
        assert_eq!(at(&pauses(&segments, &[(5_000, 6_000), (30_000, 30_900)])), [(5, 30_900)]);
        assert!(pauses(&segments, &[]).is_empty() && pauses(&[], &[(0, 900)]).is_empty());
    }

    #[test]
    fn short_phrases_share_a_paragraph() {
        let segments: Vec<TimedText> = (0..10).map(|i| seg(i * 3_000, i * 3_000 + 2_300, "a b")).collect();
        let quiet: Vec<(u64, u64)> = (0..10).map(|i| (i * 3_000 + 2_200, i * 3_000 + 3_000)).collect();
        assert_eq!(at(&pauses(&segments, &quiet)), [(6, 9_000), (12, 18_000), (18, 27_000)]);
    }

    #[test]
    fn a_text_that_is_not_its_segments_has_no_pauses() {
        let mut rec = super::super::blank_row(String::new(), None, ModelId("m".into()));
        let segments = vec![seg(0, 12_000, "one two"), seg(12_000, 20_000, "three")];
        let mut r = SttResult { text: "one two three ".into(), language: None, segments, timings: Default::default() };
        set_text(&mut rec, &r, "One two three.", &[(11_900, 13_000)]);
        assert_eq!((rec.raw.as_str(), rec.pasted.as_str()), ("one two three", "One two three."));
        assert_eq!(at(&rec.pauses), [(2, 13_000)]);
        r.text = String::new();
        set_text(&mut rec, &r, "", &[(11_900, 13_000)]);
        assert!(rec.pauses.is_empty());
    }
}
