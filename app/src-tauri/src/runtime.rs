//! The runtime actor: the only caller of `vf_core::step` and the only writer of `Phase` (CONTRACTS §4).
//! Effects run as tasks that report back with an `Input` on the same channel.

use crate::core::{Core, lock, now_iso};
use crate::events::{DeliveredEvent, LevelEvent, PhaseEvent};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri_specta::Event;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use vf_core::{
    AppId, CaptureSource, Cue, Delivery, DictationRecord, Effect, Input, ModelId, PcmChunk, Phase, Policy, RulePhase,
    SAMPLE_RATE, SessionId, SpeechEngine, SttOptions, step,
};

enum Capture {
    Mic,
    File(Arc<AtomicBool>),
    None,
}

struct Session {
    s: SessionId,
    app: Option<AppId>,
    vocabulary: Vec<String>,
    capture: Capture,
    pump: Option<JoinHandle<u64>>,
    draft: Arc<Mutex<DictationRecord>>,
    rule_hits: Arc<Mutex<Vec<i64>>>,
    pcm: Arc<Mutex<Vec<f32>>>,
    command: Option<crate::command::Ctx>,
}

struct Actor {
    core: Arc<Core>,
    phase: Phase,
    next: SessionId,
    epoch: Instant,
    session: Option<Session>,
}

pub fn spawn(core: Arc<Core>, mut rx: mpsc::UnboundedReceiver<Input>) {
    tauri::async_runtime::spawn(async move {
        let mut actor = Actor { core, phase: Phase::Idle, next: SessionId(1), epoch: Instant::now(), session: None };
        while let Some(input) = rx.recv().await {
            actor.handle(input);
        }
    });
}

fn policy(core: &Core, app: Option<&AppId>) -> Policy {
    let s = core.settings();
    let per_app = app.and_then(|a| s.output.per_app.iter().find(|o| o.app.0.eq_ignore_ascii_case(&a.0)));
    let cleanup =
        per_app.and_then(|o| o.cleanup).unwrap_or(s.text.cleanup.enabled) && s.text.cleanup.provider.is_some();
    Policy { cleanup, ..Policy::default() }
}

fn empty_draft(model: ModelId, app: Option<AppId>) -> DictationRecord {
    DictationRecord {
        id: None,
        created_at: now_iso(),
        app,
        raw: String::new(),
        after_rules: String::new(),
        after_llm: None,
        pasted: String::new(),
        fin: None,
        edit_rate: None,
        audio_ms: 0,
        stt_model: model,
        llm_model: None,
        t_stt_ms: 0,
        t_tail_ms: 0,
        t_rules_ms: 0,
        t_llm_ms: None,
        t_paste_ms: 0,
        delivery: Delivery::Copied { reason: "not delivered".into() },
        saved: false,
    }
}

impl Actor {
    fn handle(&mut self, input: Input) {
        if matches!(input, Input::HoldUp) {
            // A language press the reducer ignored (not Idle) must not arm the next session.
            self.core.lang_override.store(false, Ordering::Relaxed);
        }
        let app = self.session.as_ref().and_then(|s| s.app.clone());
        let mut pol = policy(&self.core, app.as_ref());
        let command = self.session.as_ref().is_some_and(|s| s.command.is_some());
        crate::command::apply_policy(&mut pol, command);
        let input = crate::command::gate(input, command, || crate::command::provider_ready(&self.core));
        let now_ms = self.epoch.elapsed().as_millis() as u64;
        log::debug!("input {input:?} in {:?}", self.phase);
        let (phase, effects) = step(&self.phase, input, &pol, self.next, now_ms);
        if phase.session() == Some(self.next) {
            self.next = self.next.next();
        }
        self.phase = phase;
        for e in effects {
            self.run(e);
        }
    }

    fn run(&mut self, effect: Effect) {
        let core = self.core.clone();
        match effect {
            Effect::BeginCapture { s } => self.begin(s),
            Effect::EndCapture { s } => self.end(s),
            Effect::AbortCapture { s } => {
                core.lang_override.store(false, Ordering::Relaxed);
                if let Some(sess) = self.session.take() {
                    stop_capture(&core, &sess.capture);
                    if let Some(p) = sess.pump {
                        p.abort();
                    }
                }
                crate::media::on_end(&core);
                tauri::async_runtime::spawn(async move { core.stt.cancel(s).await });
            }
            Effect::Cleanup { s, text } => {
                let Some(sess) = self.session.as_ref().filter(|x| x.s == s) else { return };
                if let Some(ctx) = sess.command.clone() {
                    let (app, draft, hits) = (sess.app.clone(), sess.draft.clone(), sess.rule_hits.clone());
                    tauri::async_runtime::spawn(async move {
                        let input = crate::command::run(&core, s, &ctx, &text, app.as_ref(), &draft, &hits).await;
                        core.send(input);
                    });
                    return;
                }
                let (app, vocabulary, draft, hits) =
                    (sess.app.clone(), sess.vocabulary.clone(), sess.draft.clone(), sess.rule_hits.clone());
                tauri::async_runtime::spawn(async move {
                    let input = match cleanup(&core, &text, app.as_ref(), vocabulary, &draft, &hits).await {
                        Ok(text) => Input::CleanupDone { s, text },
                        Err(e) => {
                            log::warn!("cleanup failed, delivering the after-rules text: {e:#}");
                            Input::CleanupFailed { s }
                        }
                    };
                    core.send(input);
                });
            }
            Effect::Deliver { s, text } => {
                let Some(sess) = self.session.as_ref().filter(|x| x.s == s) else { return };
                let (app, draft) = (sess.app.clone(), sess.draft.clone());
                tauri::async_runtime::spawn(async move {
                    let settings = core.settings();
                    let t = Instant::now();
                    let delivery = match core.output.deliver(&text, app.as_ref(), &settings.output).await {
                        Ok(d) => d,
                        Err(e) => {
                            log::error!("deliver failed: {e:#}");
                            Delivery::Copied { reason: format!("{e:#}") }
                        }
                    };
                    let t_paste = t.elapsed().as_millis() as u64;
                    {
                        let mut d = lock(&draft);
                        d.pasted = text.clone();
                        d.t_paste_ms = t_paste;
                        d.delivery = delivery.clone();
                    }
                    log::info!("delivered {} chars via {delivery:?} in {t_paste} ms", text.chars().count());
                    DeliveredEvent { text, delivery: delivery.clone() }.emit(&core.app).ok();
                    core.send(Input::Delivered { s, delivery });
                });
            }
            Effect::Persist { s } => {
                crate::media::on_end(&core);
                let Some(sess) = self.session.take().filter(|x| x.s == s) else { return };
                let draft = lock(&sess.draft).clone();
                let hits = lock(&sess.rule_hits).clone();
                let pcm = std::mem::take(&mut *lock(&sess.pcm));
                let audio = (!pcm.is_empty())
                    .then(|| crate::history_audio::write_wav(&core.paths.audio, &draft.created_at, &pcm))
                    .and_then(|r| r.map_err(|e| log::warn!("saving dictation audio: {e:#}")).ok());
                match core.store.insert_dictation(&draft, audio.as_deref()) {
                    Ok(id) => log::info!(
                        "dictation {} saved: audio_ms={} t_stt_ms={} t_tail_ms={} t_rules_ms={} t_llm_ms={:?} t_paste_ms={}",
                        id.0,
                        draft.audio_ms,
                        draft.t_stt_ms,
                        draft.t_tail_ms,
                        draft.t_rules_ms,
                        draft.t_llm_ms,
                        draft.t_paste_ms
                    ),
                    Err(e) => log::error!("saving dictation: {e:#}"),
                }
                if !hits.is_empty()
                    && let Err(e) = core.store.record_rule_hits(&hits, &now_iso())
                {
                    log::warn!("rule hits: {e:#}");
                }
            }
            Effect::Emit(phase) => {
                log::info!("phase {phase:?}");
                if matches!(phase, Phase::Idle) {
                    crate::media::on_end(&core); // also covers an empty or too-short dictation
                }
                crate::idle::set_idle(matches!(phase, Phase::Idle));
                crate::tray::set_phase(&core.app, &phase);
                crate::windows::on_phase(&core, &phase);
                PhaseEvent(phase).emit(&core.app).ok();
            }
            Effect::Cue(cue) => {
                if core.settings().audio.cues && !crate::core::headless() {
                    play_cue(cue);
                }
            }
            Effect::ClearErrorAfter { ms } => {
                crate::media::on_end(&core);
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(ms)).await;
                    core.send(Input::ClearError);
                });
            }
        }
    }

    fn begin(&mut self, s: SessionId) {
        let core = self.core.clone();
        let settings = core.settings();
        crate::media::on_begin(&core);
        let app = crate::core::focused_app();
        let command = crate::command::capture(&core);
        let vocabulary = match core.model(&settings.stt.model) {
            Some(spec) if spec.vocabulary => {
                vf_text::vocab::select(&core.store.dictionary().unwrap_or_default(), app.as_ref(), 50)
            }
            _ => Vec::new(),
        };
        let opts = SttOptions {
            language: session_language(&core.lang_override, &settings.stt),
            vocabulary: vocabulary.clone(),
            word_timestamps: false,
        };
        let (tx, rx) = mpsc::channel::<PcmChunk>(2048);
        let capture = match lock(&core.pending_audio).take() {
            Some(path) => {
                let stop = Arc::new(AtomicBool::new(false));
                feed_file(path, tx, stop.clone());
                Capture::File(stop)
            }
            None => match lock(&core.mic).as_mut() {
                Some(mic) => match mic.start(tx) {
                    Ok(()) => Capture::Mic,
                    Err(e) => {
                        log::error!("mic start: {e:#}");
                        Capture::None
                    }
                },
                None => {
                    log::error!("no mic open; the session records nothing");
                    Capture::None
                }
            },
        };
        log::info!("session {} begins (app {:?}, {} vocab terms)", s.0, app, vocabulary.len());
        let pcm = Arc::new(Mutex::new(Vec::new()));
        let pump = tokio::spawn(pump(core.clone(), s, opts, rx, settings.history.keep_audio.then(|| pcm.clone())));
        let draft = Arc::new(Mutex::new(empty_draft(settings.stt.model, app.clone())));
        self.session = Some(Session {
            s,
            app,
            vocabulary,
            capture,
            pump: Some(pump),
            draft,
            rule_hits: Arc::new(Mutex::new(Vec::new())),
            pcm,
            command,
        });
    }

    fn end(&mut self, s: SessionId) {
        let core = self.core.clone();
        let Some(sess) = self.session.as_mut().filter(|x| x.s == s) else { return };
        let released = Instant::now();
        stop_capture(&core, &sess.capture);
        let pump = sess.pump.take();
        let (app, draft, hits) = (sess.app.clone(), sess.draft.clone(), sess.rule_hits.clone());
        tauri::async_runtime::spawn(async move {
            let samples = match pump {
                Some(p) => match tokio::time::timeout(Duration::from_secs(3), p).await {
                    Ok(Ok(n)) => n,
                    _ => {
                        log::warn!("audio pump did not drain in time");
                        0
                    }
                },
                None => 0,
            };
            let audio_ms = samples * 1000 / SAMPLE_RATE as u64;
            let result = core.stt.finish(s).await;
            let t_tail = released.elapsed().as_millis() as u64;
            let input = match result {
                Ok(r) => {
                    let settings = core.settings();
                    let t = Instant::now();
                    let after_rules = vf_text::rules::apply(&r.text, &settings.text);
                    let rules = core.store.rules().unwrap_or_default();
                    let (text, rule_hits) =
                        vf_text::replace::apply(&after_rules, &rules, app.as_ref(), RulePhase::PostStt);
                    let t_rules = t.elapsed().as_millis() as u64;
                    log::info!("stt done: {} chars, tail {t_tail} ms, decode {} ms", r.text.len(), r.timings.decode_ms);
                    {
                        let mut d = lock(&draft);
                        d.raw = r.text.trim().to_string();
                        d.after_rules = text.clone();
                        d.audio_ms = audio_ms;
                        d.t_stt_ms = r.timings.decode_ms;
                        d.t_tail_ms = t_tail;
                        d.t_rules_ms = t_rules;
                    }
                    lock(&hits).extend(rule_hits);
                    Input::SttDone { s, text, audio_ms }
                }
                Err(e) => {
                    log::error!("stt failed: {e:#}");
                    Input::SttFailed { s, error: format!("{e:#}") }
                }
            };
            core.send(input);
        });
    }
}

/// The language for a new session: `alt_language` once after the language key armed `flag`.
fn session_language(flag: &AtomicBool, stt: &vf_core::Stt) -> vf_core::Language {
    if flag.swap(false, Ordering::Relaxed) { stt.alt_language.clone() } else { stt.language.clone() }
}

fn stop_capture(core: &Core, capture: &Capture) {
    match capture {
        Capture::Mic => {
            if let Some(mic) = lock(&core.mic).as_mut()
                && let Err(e) = mic.stop()
            {
                log::warn!("mic stop: {e:#}");
            }
        }
        Capture::File(stop) => stop.store(true, Ordering::Relaxed),
        Capture::None => {}
    }
}

/// `pcm` is `Some` when "Keep dictation audio" was on at `begin`; it collects the session's audio (capped).
async fn pump(
    core: Arc<Core>,
    s: SessionId,
    opts: SttOptions,
    mut rx: mpsc::Receiver<PcmChunk>,
    pcm: Option<Arc<Mutex<Vec<f32>>>>,
) -> u64 {
    crate::idle::ensure_loaded(&core).await;
    let began = core.stt.begin(s, opts).await;
    if let Err(e) = &began {
        log::error!("stt begin: {e:#}");
    }
    let mut meter = vf_audio::LevelMeter::new(30);
    let mut samples = 0u64;
    while let Some(chunk) = rx.recv().await {
        samples += chunk.samples.len() as u64;
        if let Some(pcm) = &pcm {
            crate::history_audio::keep(&mut lock(pcm), &chunk.samples);
        }
        if let Some(rms) = meter.feed(&chunk.samples, std::time::Instant::now()) {
            LevelEvent { rms }.emit(&core.app).ok();
        }
        if began.is_ok()
            && let Err(e) = core.stt.push(s, chunk.samples).await
        {
            log::error!("stt push: {e:#}");
        }
    }
    samples
}

fn feed_file(path: PathBuf, tx: mpsc::Sender<PcmChunk>, stop: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let pcm = match vf_stt::worker::read_wav(&path, vf_core::Channel::Mono) {
            Ok(p) => p,
            Err(e) => {
                log::error!("audio file {}: {e:?}", path.display());
                return;
            }
        };
        log::info!("e2e audio file {} ({} samples)", path.display(), pcm.len());
        let step = SAMPLE_RATE as usize / 10;
        let start = Instant::now();
        for (i, chunk) in pcm.chunks(step).enumerate() {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let at_ms = i as u64 * 100;
            if tx.blocking_send(PcmChunk { at_ms, samples: chunk.to_vec() }).is_err() {
                return;
            }
            let due = Duration::from_millis(at_ms + 100);
            if let Some(wait) = due.checked_sub(start.elapsed()) {
                std::thread::sleep(wait);
            }
        }
        #[cfg(feature = "e2e")]
        crate::e2e::events::note("AudioFileEnd", serde_json::json!({ "path": path, "kind": "Dictation" }));
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(10));
        }
    });
}

async fn cleanup(
    core: &Core,
    text: &str,
    app: Option<&AppId>,
    vocabulary: Vec<String>,
    draft: &Mutex<DictationRecord>,
    hits: &Mutex<Vec<i64>>,
) -> anyhow::Result<String> {
    let settings = core.settings();
    let c = &settings.text.cleanup;
    let id = c.provider.as_ref().ok_or_else(|| anyhow::anyhow!("no cleanup provider"))?;
    let provider = core.provider(id).ok_or_else(|| anyhow::anyhow!("unknown provider {}", id.0))?;
    let llm = vf_llm::generator(&provider, &c.model)?;
    let over = app.and_then(|a| settings.output.per_app.iter().find(|o| o.app.0.eq_ignore_ascii_case(&a.0)));
    let style = over.and_then(|o| o.style).unwrap_or(c.style);
    let prompt = over
        .and_then(|o| o.prompt.as_ref())
        .or(c.prompt.as_ref())
        .and_then(|id| c.prompts.iter().find(|p| &p.id == id))
        .map(|p| p.template.clone());
    let ctx = vf_llm::CleanupCtx { style, app: app.cloned(), vocabulary, prompt };
    let t = Instant::now();
    let cleaned = vf_llm::cleanup(llm.as_ref(), text, &ctx).await?;
    let t_llm = t.elapsed().as_millis() as u64;
    let rules = core.store.rules().unwrap_or_default();
    let (out, rule_hits) = vf_text::replace::apply(&cleaned, &rules, app, RulePhase::PostLlm);
    {
        let mut d = lock(draft);
        d.after_llm = Some(out.clone());
        d.t_llm_ms = Some(t_llm);
        d.llm_model =
            Some(if c.model.is_empty() { provider.default_model.clone().unwrap_or_default() } else { c.model.clone() });
    }
    lock(hits).extend(rule_hits);
    Ok(out)
}

/// VoiceFlow's own soft cues, generated by `scripts/gen-cues.py` and played in-process (no desktop sound theme).
fn cue_wav(cue: Cue) -> &'static [u8] {
    match cue {
        Cue::Start => include_bytes!("../cues/start.wav"),
        Cue::Stop => include_bytes!("../cues/stop.wav"),
        Cue::Cancel => include_bytes!("../cues/cancel.wav"),
        Cue::Busy => include_bytes!("../cues/busy.wav"),
        Cue::Error => include_bytes!("../cues/error.wav"),
    }
}

fn play_cue(cue: Cue) {
    vf_audio::playback::play_wav(cue_wav(cue));
}

#[cfg(test)]
mod tests {
    use super::*;
    use vf_core::{Language, Stt};

    #[test]
    fn language_override_is_one_shot() {
        let stt = Stt { alt_language: Language::Code("de".into()), ..Stt::default() };
        let flag = AtomicBool::new(true);
        assert_eq!(session_language(&flag, &stt), Language::Code("de".into()));
        assert_eq!(session_language(&flag, &stt), Language::Auto);
    }

    #[test]
    fn cues_are_short_quiet_mono_and_unclipped() {
        for cue in [Cue::Start, Cue::Stop, Cue::Cancel, Cue::Busy, Cue::Error] {
            let wav = cue_wav(cue);
            assert!(wav.len() < 30_000, "{cue:?} is {} bytes", wav.len());
            let (pcm, rate) = vf_audio::playback::decode_wav(wav).unwrap();
            let secs = pcm.len() as f32 / rate as f32;
            let peak = pcm.iter().fold(0f32, |m, v| m.max(v.abs()));
            assert!((0.1..0.6).contains(&secs), "{cue:?} lasts {secs} s");
            assert!((0.05..0.5).contains(&peak), "{cue:?} peaks at {peak}");
        }
    }
}
