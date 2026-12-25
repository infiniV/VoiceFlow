//! Runs the take machine: the only caller of `vf_core::Machine::step`. Slow work runs in tasks that answer with a
//! [`Msg`]; each answer names its take.

use super::audio::{self, Recording, record};
use super::{Msg, audio_path, blank_row, cues, decode, finish_row, mic, samples_ms, when_closed};
use crate::core::{Core, lock, now_iso};
use crate::events::{DeliveredEvent, PhaseEvent, TakeEvent};
use crate::pill::{self, Reached};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri_specta::Event as _;
use tokio::sync::mpsc;
use vf_core::{
    AppId, Cue, Decode, Delivery, DictationRecord, Effect, Empty, Event, Heard, Machine, Outcome, OutputMode, PcmChunk,
    Phase, SAMPLE_RATE, SentTo, SessionId, Settings, SttOptions, TalkKey,
};
use vf_store::NewTake;

const BUSY_TICK: Duration = Duration::from_millis(200);
/// Often enough to notice that the speech model has been idle.
const IDLE_TICK: Duration = Duration::from_secs(30);
/// The microphone goes on this long after the key comes up: the last sound is still on its way through the device. The
/// paste waits longer than this for the hand to leave the keys, counted from the same moment.
const TAIL: Duration = Duration::from_millis(80);
/// Our own sounds are over by then. One that plays when the key goes down could pass for a first word.
const SOUND_OVER: Duration = Duration::from_millis(1_500);

enum Capture {
    Mic(u64),
    File(Arc<AtomicBool>),
}

/// Everything about one take that the machine does not need. The settings are frozen at key down, so a change during
/// the take cannot touch it.
struct Take {
    row: DictationRecord,
    /// Relative to the data folder.
    audio: PathBuf,
    /// Waits for the microphone.
    wav: Option<vf_audio::WavWriter>,
    settings: Settings,
    opts: SttOptions,
    hits: Vec<i64>,
    capture: Option<Capture>,
    /// What this take can say about closing the microphone when idle.
    judged: Option<vf_audio::Judged>,
    /// One of our own sounds may still have played when the key went down.
    after_sound: bool,
    recording: Option<Recording>,
    live: Option<decode::Live>,
    released: Instant,
    /// The window that had the focus then: the text goes there and nowhere else.
    target: Option<vf_output::Window>,
    /// The file names of the project in that window.
    names: vf_context::Found,
}

struct Actor {
    core: Arc<Core>,
    projects: vf_context::Projects,
    machine: Machine,
    takes: HashMap<SessionId, Take>,
    /// Answers to effects that need no task, stepped before the message is done.
    queue: VecDeque<Event>,
    /// `Machine::key_held` for the tasks that wait to paste.
    key_held: Arc<AtomicBool>,
    shown: Phase,
    epoch: Instant,
    last_use: Instant,
    /// The take whose last sound is still coming in, and our sounds that wait for it: the open microphone would hear them.
    tail: Option<(SessionId, Vec<Cue>)>,
    last_sound: Option<Instant>,
}

pub fn spawn(core: Arc<Core>, mut rx: mpsc::UnboundedReceiver<Msg>) {
    tauri::async_runtime::spawn(async move {
        let now = Instant::now();
        let mut actor = Actor {
            core,
            projects: Default::default(),
            machine: Machine::default(),
            takes: HashMap::new(),
            queue: VecDeque::new(),
            key_held: Arc::default(),
            shown: Phase::Idle,
            epoch: now,
            last_use: now,
            tail: None,
            last_sound: None,
        };
        let mut ticked = now;
        loop {
            let every = if actor.machine.is_idle() { IDLE_TICK.min(crate::idle::look_every()) } else { BUSY_TICK };
            match tokio::time::timeout(every.saturating_sub(ticked.elapsed()), rx.recv()).await {
                Ok(Some(msg)) => actor.handle(msg),
                Ok(None) => return,
                Err(_) => {
                    ticked = Instant::now();
                    actor.handle(Event::Tick.into());
                    actor.unload_if_idle();
                    actor.core.mics.tick(ticked);
                    if actor.machine.is_idle() {
                        mic::tell_skipped(&actor.core);
                    }
                }
            }
        }
    });
}

/// For the log, which never holds dictated text (`Phase::Cleaning` carries some).
fn phase_name(p: &Phase) -> &'static str {
    match p {
        Phase::Idle => "idle",
        Phase::Starting { .. } => "starting",
        Phase::Recording { .. } => "recording",
        Phase::Transcribing { .. } => "transcribing",
        Phase::Cleaning { .. } => "cleaning",
        Phase::Delivering { .. } => "delivering",
    }
}

fn wants_cleanup(s: &Settings, app: Option<&AppId>) -> bool {
    let per_app = app.and_then(|a| s.output.per_app.iter().find(|o| o.app.0.eq_ignore_ascii_case(&a.0)));
    per_app.and_then(|o| o.cleanup).unwrap_or(s.text.cleanup.enabled) && s.text.cleanup.provider.is_some()
}

impl Actor {
    fn handle(&mut self, msg: Msg) {
        let event = match msg {
            Msg::Event(e) => Some(e),
            Msg::TailOver(s) => {
                self.end_capture(s);
                None
            }
            Msg::StartSound(s) => {
                if matches!(self.machine.phase(), Phase::Recording { s: now, .. } if now == s) {
                    self.play(Cue::Start);
                }
                None
            }
            Msg::Decoded { s, how, at, result } => self.decoded(s, how, at, result),
            Msg::Polished { s, result } => Some(self.polished(s, result)),
            Msg::Landed { s, took_ms, result } => Some(self.landed(s, took_ms, result)),
        };
        self.queue.extend(event);
        while let Some(event) = self.queue.pop_front() {
            let now = self.epoch.elapsed().as_millis() as u64;
            let effects = self.machine.step(event, now);
            self.key_held.store(self.machine.key_held(), Ordering::Release);
            for e in effects {
                self.run(e);
            }
        }
        self.show();
    }

    fn show(&mut self) {
        let phase = self.machine.phase();
        if phase == self.shown {
            return;
        }
        log::info!("phase {}", phase_name(&phase));
        self.last_use = Instant::now();
        crate::updates::take_is_on(phase != Phase::Idle);
        crate::tray::set_phase(&self.core.app, &phase);
        crate::windows::on_phase(&self.core, &phase);
        PhaseEvent(phase.clone()).emit(&self.core.app).ok();
        self.shown = phase;
    }

    fn unload_if_idle(&self) {
        let after = self.core.settings().stt.unload_after;
        if self.machine.is_idle()
            && self.core.stt.is_running()
            && crate::idle::should_unload(self.last_use.elapsed(), after)
        {
            let core = self.core.clone();
            tauri::async_runtime::spawn(async move { core.stt.unload().await });
        }
    }

    fn run(&mut self, effect: Effect) {
        match effect {
            Effect::Begin { s, key } => self.begin(s, key),
            Effect::OpenMic(s) => self.start_capture(s),
            Effect::Seal(s) => self.seal(s),
            Effect::Decode { s, how } => self.decode(s, how),
            Effect::Polish { s, text } => self.polish(s, text),
            Effect::Deliver { s, text } => self.deliver(s, text),
            Effect::Finish { s, outcome } => self.finish(s, outcome),
            Effect::Cue(Cue::Start) => self.start_sound(),
            Effect::Cue(cue) => match &mut self.tail {
                Some((_, waiting)) => waiting.push(cue),
                None => self.play(cue),
            },
        }
    }

    fn play(&mut self, cue: Cue) {
        if !self.core.settings().audio.cues {
            return;
        }
        #[cfg(feature = "e2e")]
        crate::e2e::events::note("Cue", serde_json::json!(format!("{cue:?}")));
        if !crate::core::headless() {
            self.last_sound = Some(Instant::now());
            cues::play(cue);
        }
    }

    /// Plays the start sound now, or as soon as it cannot pass for the first word of the take.
    fn start_sound(&mut self) {
        let Phase::Recording { s, .. } = self.machine.phase() else { return };
        let wait = match self.takes.get(&s).and_then(|t| t.capture.as_ref()) {
            Some(Capture::Mic(id)) => self.core.mics.quiet_for(*id),
            _ => Duration::ZERO,
        };
        if wait.is_zero() {
            return self.play(Cue::Start);
        }
        self.after(wait, Msg::StartSound(s));
    }

    fn after(&self, wait: Duration, msg: Msg) {
        let core = self.core.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(wait).await;
            core.send(msg);
        });
    }

    fn begin(&mut self, s: SessionId, key: TalkKey) {
        let core = &self.core;
        // First of all: a closed microphone needs every millisecond.
        if lock(&core.pending_audio).is_none() {
            core.mics.press(Instant::now());
        }
        let settings = core.settings();
        let window = core.output.focused();
        if settings.text.file_names {
            self.projects.warm(window.as_ref().and_then(|w| w.terminal()));
        }
        let app = window.and_then(|w| w.app);
        let vocabulary = match core.model(&settings.stt.model) {
            Some(spec) if spec.vocabulary => {
                vf_text::vocab::select(&core.store.dictionary().unwrap_or_default(), app.as_ref(), 50)
            }
            _ => Vec::new(),
        };
        let language = match key {
            TalkKey::Main => settings.stt.language.clone(),
            TalkKey::Language => settings.stt.alt_language.clone(),
        };
        log::info!("take {} begins (app {:?}, {} vocab terms)", s.0, app, vocabulary.len());
        let uid = uuid::Uuid::now_v7().to_string();
        let audio = audio_path(&core.paths, &uid);
        let mut row = blank_row(now_iso(), app, settings.stt.model.clone());
        let wav = match vf_audio::WavWriter::create(&core.paths.data_dir.join(&audio), 1, SAMPLE_RATE) {
            Ok(w) => Some(w),
            Err(e) => {
                log::error!("creating a dictation's audio file: {e:#}");
                self.queue.push_back(Event::JournalFailed(s, format!("could not save audio: {e:#}")));
                None
            }
        };
        match core.store.begin_take(&NewTake { uid: &uid, audio: &audio, language: &language, record: &row }) {
            Ok(id) => row.id = Some(id),
            Err(e) => log::error!("creating a dictation's row: {e:#}"),
        }
        let opts = SttOptions { language, vocabulary, ..Default::default() };
        let take = Take {
            row,
            audio,
            wav,
            settings,
            opts,
            hits: Vec::new(),
            capture: None,
            judged: None,
            after_sound: self.last_sound.is_some_and(|t| t.elapsed() < SOUND_OVER),
            recording: None,
            live: None,
            released: Instant::now(),
            target: None,
            names: Default::default(),
        };
        self.takes.insert(s, take);
    }

    /// Connects the microphone to the take's file. One that is still opening follows by itself, and [`record`] says when.
    fn start_capture(&mut self, s: SessionId) {
        if !self.machine.is_opening(s) {
            return;
        }
        let core = self.core.clone();
        // No file means the take has already failed; `JournalFailed` is in the queue.
        let Some(take) = self.takes.get_mut(&s).filter(|t| t.wav.is_some()) else { return };
        let Some(wav) = take.wav.take() else { return };
        let (tx, rx) = mpsc::channel::<PcmChunk>(2048);
        let mut mic = None;
        take.capture = Some(if let Some(path) = lock(&core.pending_audio).take() {
            let stop = Arc::new(AtomicBool::new(false));
            audio::feed_file(path, tx, stop.clone());
            Capture::File(stop)
        } else {
            let c = core.mics.start(tx);
            mic = Some(c);
            Capture::Mic(c.id)
        });
        let (to_stt, from_mic) = mpsc::unbounded_channel();
        take.recording = Some(record(core.clone(), s, mic, wav, rx, to_stt));
        let (model, compute) = (take.row.stt_model.clone(), take.settings.stt.compute);
        let words = crate::windows::shows_words(&core, &take.settings.ui);
        take.live = Some(decode::live(core, s, model, compute, take.opts.clone(), words, from_mic));
        if mic.is_none_or(|m| m.live) {
            self.queue.push_back(Event::MicOpened(s));
        }
    }

    fn seal(&mut self, s: SessionId) {
        self.core.stt.hush(s);
        let Some(take) = self.takes.get_mut(&s) else { return };
        take.released = Instant::now();
        take.target = self.core.output.focused();
        self.core.output.get_ready();
        // People click into another field while they talk. The rules, the cleanup and the paste follow them.
        if let Some(app) = take.target.as_ref().and_then(|w| w.app.clone()) {
            take.row.app = Some(app);
        }
        if take.settings.text.file_names {
            take.names = self.projects.find(take.target.as_ref().and_then(|w| w.terminal()));
        }
        if let Some(r) = &take.recording {
            r.sealed.store(true, Ordering::Release);
        }
        if take.capture.is_some() {
            self.tail = Some((s, Vec::new()));
            self.after(TAIL, Msg::TailOver(s));
        }
    }

    /// Lets go of the microphone and plays the sounds that waited for it. The stop sound is left out when the next take is
    /// already listening.
    fn end_capture(&mut self, s: SessionId) {
        if let Some(take) = self.takes.get_mut(&s) {
            if let Some(r) = &take.recording {
                r.sealed.store(true, Ordering::Release);
            }
            match take.capture.take() {
                Some(Capture::Mic(id)) => take.judged = self.core.mics.stop(id),
                Some(Capture::File(stop)) => stop.store(true, Ordering::Relaxed),
                None => {}
            }
        }
        let Some((_, waiting)) = self.tail.take_if(|(t, _)| *t == s) else { return };
        let listening = matches!(self.machine.phase(), Phase::Starting { .. } | Phase::Recording { .. });
        for cue in waiting {
            if cue != Cue::Stop || !listening {
                self.play(cue);
            }
        }
    }

    /// Whether this take's first word would have been, or was, clipped by a microphone that closes when idle.
    fn judge_first_word(&self, take: &Take) {
        let (Some(judged), Some(r)) = (&take.judged, &take.recording) else { return };
        if take.after_sound {
            return;
        }
        let early = judged.early(&lock(&r.heard).voice);
        self.core.mics.judge(judged, !take.row.raw.is_empty(), early);
    }

    fn decode(&mut self, s: SessionId, how: Decode) {
        let Some(take) = self.takes.get_mut(&s) else { return };
        let core = self.core.clone();
        let live = take.live.take();
        let closed = take.recording.as_ref().map(|r| r.closed.clone());
        let wav = core.paths.data_dir.join(&take.audio);
        let (model, compute, opts) = (take.row.stt_model.clone(), take.settings.stt.compute, take.opts.clone());
        tauri::async_runtime::spawn(async move {
            if how != Decode::Live
                && let Some(closed) = closed
            {
                audio::wait_closed(closed).await;
            }
            let result = match (how, live) {
                (Decode::Live, Some(live)) => live.task.await.unwrap_or_else(|e| Err(e.into())),
                (Decode::Live, None) => Err(anyhow::anyhow!("nothing was recorded")),
                (Decode::Again, _) => decode::redo(&core, &wav, &model, compute, opts, vf_stt::Lane::Live).await,
            };
            core.send(Msg::Decoded { s, how, at: Instant::now(), result });
        });
    }

    fn decoded(
        &mut self,
        s: SessionId,
        how: Decode,
        at: Instant,
        result: anyhow::Result<vf_core::SttResult>,
    ) -> Option<Event> {
        // An answer that comes after the machine moved on must not change the row.
        if !self.machine.is_decoding(s) {
            return None;
        }
        #[cfg(feature = "e2e")]
        let result = crate::e2e::faults::on_decode(result);
        let take = self.takes.get_mut(&s)?;
        let heard = match result {
            Ok(r) => {
                let t = Instant::now();
                let (text, hits) =
                    decode::after_rules(&self.core, &take.settings, take.row.app.as_ref(), r.text.trim());
                take.row.t_rules_ms = t.elapsed().as_millis() as u64;
                take.row.t_stt_ms = r.timings.decode_ms;
                take.row.t_tail_ms = at.saturating_duration_since(take.released).as_millis() as u64;
                log::info!("stt {how:?}: {} chars, tail {} ms", r.text.len(), take.row.t_tail_ms);
                let quiet = take.recording.as_ref().map_or_else(Vec::new, |r| lock(&r.heard).quiet());
                decode::set_text(&mut take.row, &r, &text, &quiet);
                take.hits = hits;
                Ok(if !text.trim().is_empty() {
                    Heard::Text { text, polish: wants_cleanup(&take.settings, take.row.app.as_ref()) }
                } else if take.row.raw.is_empty() {
                    Heard::Nothing(take.recording.as_ref().map_or(Empty::DeadMic, |r| lock(&r.heard).nothing()))
                } else {
                    // The rules removed all of it: only fillers, or "scratch that".
                    Heard::Nothing(Empty::NoSpeech)
                })
            }
            Err(e) => {
                log::error!("stt {how:?} failed: {e:#}");
                Err(format!("{e:#}"))
            }
        };
        Some(Event::Decoded { s, how, heard })
    }

    fn polish(&mut self, s: SessionId, text: String) {
        let Some(take) = self.takes.get_mut(&s) else { return };
        let (core, settings, app) = (self.core.clone(), take.settings.clone(), take.row.app.clone());
        let provider = match decode::service(&core, &settings) {
            Ok(p) => p,
            Err(e) => return core.send(Msg::Polished { s, result: Err(e.into()) }),
        };
        // Before the request, so it stays true whatever happens to the take or to VoiceFlow from here on.
        take.row.sent_to = SentTo::Service(provider.name.clone());
        if let Some(Err(e)) = take.row.id.map(|id| core.store.set_sent_to(id, &take.row.sent_to)) {
            log::warn!("saving where a dictation went: {e:#}");
        }
        let vocabulary = take.opts.vocabulary.clone();
        tauri::async_runtime::spawn(async move {
            let result = decode::polish(&core, &settings, &provider, app.as_ref(), vocabulary, &text).await;
            core.send(Msg::Polished { s, result });
        });
    }

    fn polished(&mut self, s: SessionId, result: anyhow::Result<decode::Polished>) -> Event {
        let polishing = self.machine.is_polishing(s);
        let text = match (result, self.takes.get_mut(&s).filter(|_| polishing)) {
            (Ok(p), Some(take)) => {
                take.row.after_llm = Some(p.text.clone());
                take.row.pasted = p.text.clone();
                take.row.t_llm_ms = Some(p.took_ms);
                take.row.llm_model = Some(p.model);
                take.hits.extend(p.hits);
                Some(p.text)
            }
            (Err(e), take) => {
                if let Some(take) = take.filter(|_| e.is::<decode::NotSent>()) {
                    take.row.sent_to = SentTo::Nobody;
                }
                log::warn!("cleanup failed, delivering the after-rules text: {}", vf_llm::log_reason(&e));
                None
            }
            (Ok(_), None) => None,
        };
        Event::Polished { s, text }
    }

    fn deliver(&mut self, s: SessionId, text: String) {
        let Some(take) = self.takes.get_mut(&s) else { return };
        // After the AI rewrite, so its service never sees a name the user did not say.
        let text = decode::with_names(&self.core, &take.names, &take.hits, text);
        take.row.pasted = text.clone();
        let (core, key_held) = (self.core.clone(), self.key_held.clone());
        let (target, settings) = (take.target.clone(), take.settings.output.clone());
        tauri::async_runtime::spawn(async move {
            let t = Instant::now();
            let mut held_too_long = false;
            while settings.mode == OutputMode::Paste && core.hands.on_keys(Instant::now()) {
                if t.elapsed() >= vf_output::HANDS_WAIT {
                    held_too_long = true;
                    break;
                }
                // Not our key any more: the text waits for the new take's key, however long that is held.
                if key_held.load(Ordering::Acquire) {
                    return core.send(Event::KeysBusy(s));
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            let result = if held_too_long {
                core.output.keys_held(&text, target.as_ref(), &settings).await
            } else {
                core.output.deliver(&text, target.as_ref(), &settings).await
            };
            core.send(Msg::Landed { s, took_ms: t.elapsed().as_millis() as u64, result });
        });
    }

    fn landed(&mut self, s: SessionId, took_ms: u64, result: anyhow::Result<Delivery>) -> Event {
        let result = result.map_err(|e| {
            log::error!("deliver failed: {e:#}");
            format!("{e:#}")
        });
        if let (Some(take), Ok(delivery)) = (self.takes.get_mut(&s), &result) {
            take.row.t_paste_ms = took_ms;
            take.row.delivery = delivery.clone();
            log::info!("delivered {} chars via {delivery:?} in {took_ms} ms", take.row.pasted.chars().count());
            DeliveredEvent { text: take.row.pasted.clone(), delivery: delivery.clone() }.emit(&self.core.app).ok();
        }
        Event::Landed { s, result: result.map(|_| ()) }
    }

    fn finish(&mut self, s: SessionId, outcome: Outcome) {
        // A cancelled take, or one whose microphone never opened, still holds it.
        self.end_capture(s);
        let Some(mut take) = self.takes.remove(&s) else { return };
        if outcome != Outcome::TooShort {
            self.judge_first_word(&take);
        }
        let core = &self.core;
        if let Some(live) = take.live.take() {
            live.cancel();
        } else if outcome == Outcome::Cancelled {
            core.stt.cancel(s);
        }
        let closed = take.recording.as_ref().map(|r| r.closed.clone());
        let (samples, levels) = take.recording.as_ref().map_or((0, Vec::new()), |r| {
            let heard = lock(&r.heard);
            (heard.samples, heard.levels())
        });
        let reached = match &take.recording {
            // The file could not be made.
            None => Reached::NoAudio,
            Some(_) if samples == 0 => Reached::NoMic,
            Some(_) => Reached::Audio,
        };
        pill::ended(core, s, &outcome, &take.row, &take.settings.output, reached);
        // Closes the file of a take whose microphone never opened.
        drop(take.wav.take());
        let closed = closed.unwrap_or_else(|| tokio::sync::watch::channel(true).1);
        if outcome == Outcome::TooShort {
            log::info!("take {}: too short, dropped", s.0);
            if let Some(id) = take.row.id {
                when_closed(core, closed, move |core| {
                    if let Err(e) = core.store.delete_dictation(id) {
                        log::warn!("dropping a short take: {e:#}");
                    }
                    // A page that read the history meanwhile shows the row as still running.
                    TakeEvent { id: Some(id), outcome: Outcome::TooShort, notice: None }.emit(&core.app).ok();
                });
            }
            return;
        }
        take.row.audio_ms = samples_ms(samples);
        let keep = samples > 0 && (outcome != Outcome::Delivered || core.settings().history.keep_audio);
        let kind = outcome_name(&outcome);
        finish_row(core, &mut take.row, outcome, &take.audio);
        let r = &take.row;
        if let Some(id) = r.id.filter(|_| !levels.is_empty())
            && let Err(e) = core.store.set_levels(id, &levels)
        {
            log::warn!("saving a dictation's loudness: {e:#}");
        }
        log::info!(
            "dictation {} saved: {kind} audio_ms={} t_stt_ms={} t_tail_ms={} t_rules_ms={} t_llm_ms={:?} t_paste_ms={}",
            r.id.map_or(0, |id| id.0),
            r.audio_ms,
            r.t_stt_ms,
            r.t_tail_ms,
            r.t_rules_ms,
            r.t_llm_ms,
            r.t_paste_ms
        );
        if let (false, Some(id)) = (keep, r.id) {
            when_closed(core, closed, move |core| {
                if let Err(e) = core.store.drop_audio(id) {
                    log::warn!("dropping a dictation's audio: {e:#}");
                }
            });
        }
        if !take.hits.is_empty()
            && let Err(e) = core.store.record_rule_hits(&take.hits, &now_iso())
        {
            log::warn!("rule hits: {e:#}");
        }
    }
}

/// Without the error text, which may quote anything.
fn outcome_name(o: &Outcome) -> String {
    match o {
        Outcome::Failed { .. } => "Failed".into(),
        o => format!("{o:?}"),
    }
}
