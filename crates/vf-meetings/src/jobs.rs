use crate::pieces::{Of, Pieces};
use crate::transcript::{channels_for, merge_channels, tag};
use anyhow::{Context, bail};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::Instant;
use vf_core::{
    ComputePref, FileJob, JobKind, JobState, LlmRequest, MeetingSegment, ModelSpec, Piece, RecordingId, Result,
    Speaker, SpeechEngine, SttOptions, TextGenerator,
};

const PROGRESS_EVERY: Duration = Duration::from_millis(500);
const CHUNK_CHARS: usize = 10_000;

const SUMMARY_SYSTEM: &str = "You summarize meeting transcripts. \"Me\" is the person who recorded the meeting and \
\"Them\" is everyone else. Write a concise Markdown summary with these sections: Overview (two or three sentences), \
Key points, Decisions, Action items (with owners when stated). Leave out a section that would be empty. Use only \
what the transcript says.";
const MAP_SYSTEM: &str = "You take notes on one part of a longer meeting transcript. List the key points, decisions \
and action items in this part as short bullets. Use only what the text says.";
const TITLE_SYSTEM: &str = "Write a short title (at most eight words) for the meeting described below. Reply with \
the title only, without quotes or a trailing period.";

#[derive(Debug, Clone)]
pub struct Job {
    pub id: RecordingId,
    pub kind: JobKind,
    pub audio_path: PathBuf,
    pub channels: u8,
    pub opts: SttOptions,
    /// For `Transcribe`: what to do it with.
    pub speech: Option<Speech>,
    /// For `Summarize`: the transcript to summarize.
    pub transcript: Option<String>,
    pub summary_prompt: Option<String>,
    pub want_title: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Speech {
    pub model: ModelSpec,
    pub model_path: PathBuf,
    pub compute: ComputePref,
    /// The folder where the pieces of an unfinished transcript wait. Call [`crate::forget_pieces`] when it is saved.
    pub pieces: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub enum JobOutput {
    Transcript(Vec<MeetingSegment>),
    Summary { text: String, title: Option<String> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct JobUpdate {
    pub id: RecordingId,
    pub kind: JobKind,
    pub state: JobState,
    /// Set once, with `JobState::Done`.
    pub output: Option<JobOutput>,
}

enum Cmd {
    Enqueue(Box<Job>),
    Cancel(RecordingId),
}

type SharedLlm = Arc<Mutex<Option<Arc<dyn TextGenerator>>>>;
/// Recording + kind of every queued or running job; `enqueue` refuses a second one.
type Active = Arc<Mutex<Vec<(RecordingId, JobKind)>>>;

/// Runs one job at a time on its own thread. Updates at no more than 2 Hz per job. A cancelled job reports
/// `JobState::Idle`.
pub struct JobQueue {
    cmds: mpsc::UnboundedSender<Cmd>,
    llm: SharedLlm,
    pending: Arc<AtomicUsize>,
    active: Active,
}

impl JobQueue {
    pub fn new(
        engine: Arc<dyn SpeechEngine>,
        llm: Option<Arc<dyn TextGenerator>>,
        updates: tokio::sync::mpsc::Sender<JobUpdate>,
    ) -> JobQueue {
        let (cmds, rx) = mpsc::unbounded_channel();
        let llm: SharedLlm = Arc::new(Mutex::new(llm));
        let pending = Arc::new(AtomicUsize::new(0));
        let active: Active = Arc::default();
        let worker = Worker {
            engine,
            llm: llm.clone(),
            updates,
            rx,
            queue: VecDeque::new(),
            closed: false,
            pending: pending.clone(),
            active: active.clone(),
        };
        std::thread::Builder::new()
            .name("vf-meeting-jobs".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread().enable_time().build();
                match rt {
                    Ok(rt) => rt.block_on(worker.run()),
                    Err(e) => log::error!("meeting job runtime failed to start: {e}"),
                }
            })
            .expect("spawning the meeting job thread");
        JobQueue { cmds, llm, pending, active }
    }

    /// True when no job is queued or running. Updated before a job's final update is sent, so a receiver of
    /// a terminal update sees the queue as it stands after that job.
    pub fn is_idle(&self) -> bool {
        self.pending.load(Ordering::SeqCst) == 0
    }

    pub fn set_llm(&self, llm: Option<Arc<dyn TextGenerator>>) {
        *self.llm.lock().unwrap() = llm;
    }

    /// Queues `job` unless a job with the same recording and kind is already queued or running, in which case
    /// nothing happens and this returns false (auto-transcribe plus a Transcribe press must not run twice).
    pub fn enqueue(&self, job: Job) -> bool {
        self.enqueue_with(job, || Ok::<(), std::convert::Infallible>(())).unwrap_or(false)
    }

    /// `enqueue`, running `accept` (e.g. marking the recording queued in the store) after the duplicate check and
    /// before the job can start, so the job's own updates always land after it. An `accept` error queues nothing.
    pub fn enqueue_with<E>(
        &self,
        job: Job,
        accept: impl FnOnce() -> std::result::Result<(), E>,
    ) -> std::result::Result<bool, E> {
        let mut active = self.active.lock().unwrap();
        if active.contains(&(job.id, job.kind)) {
            return Ok(false);
        }
        accept()?;
        active.push((job.id, job.kind));
        drop(active);
        let _ = self.cmds.send(Cmd::Enqueue(Box::new(job)));
        Ok(true)
    }

    /// True while a job of `id` is queued or running.
    pub fn has(&self, id: RecordingId) -> bool {
        self.active.lock().unwrap().iter().any(|(job, _)| *job == id)
    }

    /// Cancels the running job and drops the queued jobs of `id`.
    pub fn cancel(&self, id: RecordingId) {
        let _ = self.cmds.send(Cmd::Cancel(id));
    }
}

struct Worker {
    engine: Arc<dyn SpeechEngine>,
    llm: SharedLlm,
    updates: mpsc::Sender<JobUpdate>,
    rx: mpsc::UnboundedReceiver<Cmd>,
    queue: VecDeque<Job>,
    closed: bool,
    /// Queued jobs plus the running one; read by `JobQueue::is_idle`.
    pending: Arc<AtomicUsize>,
    active: Active,
}

impl Worker {
    fn release(&self, id: RecordingId, kind: JobKind) {
        self.active.lock().unwrap().retain(|a| *a != (id, kind));
    }

    fn count(&self, running: bool) {
        self.pending.store(self.queue.len() + usize::from(running), Ordering::SeqCst);
    }

    async fn run(mut self) {
        loop {
            if let Some(job) = self.queue.pop_front() {
                self.run_job(job).await;
            } else if self.closed {
                return;
            } else {
                match self.rx.recv().await {
                    Some(cmd) => {
                        self.handle(cmd, None).await;
                    }
                    None => return,
                }
            }
        }
    }

    /// Returns true when the command cancels `running`.
    async fn handle(&mut self, cmd: Cmd, running: Option<RecordingId>) -> bool {
        match cmd {
            Cmd::Enqueue(job) => {
                let (id, kind) = (job.id, job.kind);
                // `JobQueue::enqueue` already refused a duplicate of a queued or running job.
                self.queue.push_back(*job);
                self.count(running.is_some());
                self.emit(id, kind, JobState::Queued, None).await;
                false
            }
            Cmd::Cancel(id) => {
                let (dropped, kept): (Vec<Job>, Vec<Job>) = self.queue.drain(..).partition(|q| q.id == id);
                self.queue = kept.into();
                self.count(running.is_some() && running != Some(id));
                for job in dropped {
                    self.release(job.id, job.kind);
                    self.emit(job.id, job.kind, JobState::Idle, None).await;
                }
                running == Some(id)
            }
        }
    }

    async fn run_job(&mut self, job: Job) {
        self.count(true);
        self.emit(job.id, job.kind, JobState::Running { progress: 0.0 }, None).await;
        let (progress_tx, mut progress_rx) = mpsc::channel::<f32>(64);
        let engine = self.engine.clone();
        let llm = self.llm.lock().unwrap().clone();
        let work = execute(job.clone(), engine, llm, progress_tx);
        tokio::pin!(work);
        let mut last_progress = Instant::now();
        loop {
            tokio::select! {
                result = &mut work => {
                    self.count(false);
                    self.release(job.id, job.kind);
                    match result {
                        Ok(output) => self.emit(job.id, job.kind, JobState::Done, Some(output)).await,
                        Err(e) => {
                            match job.kind {
                                JobKind::Transcribe => {
                                    log::warn!("the transcript of recording {} failed: {}", job.id.0, e.root_cause())
                                }
                                // A service's answer may quote the meeting. The user sees it with the recording.
                                JobKind::Summarize => log::warn!("the summary of recording {} failed", job.id.0),
                            }
                            self.emit(job.id, job.kind, JobState::Failed { error: format!("{e:#}") }, None).await
                        }
                    }
                    return;
                }
                Some(p) = progress_rx.recv() => {
                    if last_progress.elapsed() >= PROGRESS_EVERY {
                        last_progress = Instant::now();
                        self.emit(job.id, job.kind, JobState::Running { progress: p.clamp(0.0, 1.0) }, None).await;
                    }
                }
                cmd = self.rx.recv(), if !self.closed => match cmd {
                    Some(cmd) => {
                        if self.handle(cmd, Some(job.id)).await {
                            self.release(job.id, job.kind);
                            self.emit(job.id, job.kind, JobState::Idle, None).await;
                            return;
                        }
                    }
                    None => self.closed = true,
                },
            }
        }
    }

    async fn emit(&self, id: RecordingId, kind: JobKind, state: JobState, output: Option<JobOutput>) {
        let _ = self.updates.send(JobUpdate { id, kind, state, output }).await;
    }
}

async fn execute(
    job: Job,
    engine: Arc<dyn SpeechEngine>,
    llm: Option<Arc<dyn TextGenerator>>,
    progress: mpsc::Sender<f32>,
) -> Result<JobOutput> {
    match job.kind {
        vf_core::JobKind::Transcribe => transcribe(&job, &*engine, progress).await,
        vf_core::JobKind::Summarize => {
            let llm = llm.context("no AI provider is configured for summaries")?;
            let transcript = job.transcript.as_deref().map(str::trim).unwrap_or_default();
            if transcript.is_empty() {
                bail!("the recording has no transcript to summarize");
            }
            summarize(transcript, job.summary_prompt.as_deref(), job.want_title, &*llm, progress).await
        }
    }
}

async fn transcribe(job: &Job, engine: &dyn SpeechEngine, progress: mpsc::Sender<f32>) -> Result<JobOutput> {
    let speech = job.speech.as_ref().context("no speech model was given")?;
    let of = Of {
        audio: job.audio_path.clone(),
        bytes: std::fs::metadata(&job.audio_path).map_or(0, |m| m.len()),
        model: speech.model.id.clone(),
        language: job.opts.language.clone(),
    };
    let mut saved = Pieces::open(&speech.pieces, job.id, &of);
    let channels = channels_for(job.channels);
    let n = channels.len() as f32;
    let mut results = Vec::new();
    for (i, ch) in channels.into_iter().enumerate() {
        let mut side = saved.side(ch);
        if !side.done {
            let (tx, mut rx) = mpsc::unbounded_channel::<Piece>();
            let file = FileJob {
                model: speech.model.clone(),
                model_path: speech.model_path.clone(),
                compute: speech.compute,
                wav: job.audio_path.clone(),
                ch,
                opts: job.opts.clone(),
                from: side.upto,
            };
            let mut keep = |p: Piece| {
                let _ = progress.try_send((i as f32 + p.progress.clamp(0.0, 1.0)) / n);
                if p.upto > side.upto {
                    saved.add(ch, &p);
                    side.upto = p.upto;
                    side.segments.extend(p.segments);
                }
            };
            let mut work = engine.transcribe_file(file, tx);
            let result = loop {
                tokio::select! {
                    biased;
                    Some(p) = rx.recv() => keep(p),
                    result = &mut work => break result,
                }
            };
            while let Ok(p) = rx.try_recv() {
                keep(p);
            }
            result.with_context(|| format!("transcribing the {ch:?} channel"))?;
            saved.done(ch, side.upto);
        }
        results.push(side.segments);
    }
    let segments = match &results[..] {
        [left, right] => merge_channels(left, right),
        [mono] => tag(mono, Speaker::Unknown).collect(),
        _ => Vec::new(),
    };
    Ok(JobOutput::Transcript(segments))
}

async fn summarize(
    transcript: &str,
    prompt: Option<&str>,
    want_title: bool,
    llm: &dyn TextGenerator,
    progress: mpsc::Sender<f32>,
) -> Result<JobOutput> {
    let system = prompt.map(str::trim).filter(|p| !p.is_empty()).unwrap_or(SUMMARY_SYSTEM);
    let chunks = split_chunks(transcript, CHUNK_CHARS);
    let steps = if chunks.len() > 1 { chunks.len() + 1 } else { 1 } + want_title as usize;
    let user = if chunks.len() == 1 {
        transcript.to_string()
    } else {
        let mut notes = Vec::new();
        for (i, chunk) in chunks.iter().enumerate() {
            let part = complete(llm, MAP_SYSTEM, chunk, 800, 60_000).await?;
            notes.push(format!("Part {} of {}:\n{}", i + 1, chunks.len(), part.trim()));
            let _ = progress.try_send((i + 1) as f32 / steps as f32);
        }
        format!("Notes from each part of the meeting, in order:\n\n{}", notes.join("\n\n"))
    };
    let text = complete(llm, system, &user, 1500, 120_000).await?.trim().to_string();
    if text.is_empty() {
        bail!("the AI provider returned an empty summary");
    }
    let title = if want_title {
        let _ = progress.try_send((steps - 1) as f32 / steps as f32);
        match complete(llm, TITLE_SYSTEM, &text, 32, 30_000).await {
            Ok(t) => clean_title(&t),
            Err(_) => {
                log::warn!("the service sent no title for a meeting");
                None
            }
        }
    } else {
        None
    };
    Ok(JobOutput::Summary { text, title })
}

async fn complete(
    llm: &dyn TextGenerator,
    system: &str,
    user: &str,
    max_tokens: u32,
    timeout_ms: u64,
) -> Result<String> {
    llm.complete(LlmRequest { system: system.into(), user: user.into(), max_tokens, timeout_ms }).await
}

fn clean_title(raw: &str) -> Option<String> {
    let line = raw.lines().map(str::trim).find(|l| !l.is_empty())?;
    let t = line.trim_start_matches(['#', ' ']).trim_matches(['"', '\'', '*', '`', ' ']).trim_end_matches('.');
    let t: String = t.chars().take(80).collect();
    (!t.is_empty()).then_some(t)
}

/// Splits at line breaks into chunks of about `max` characters; a single longer line is split by characters.
fn split_chunks(text: &str, max: usize) -> Vec<String> {
    let mut chunks = vec![String::new()];
    for line in text.lines() {
        let mut rest: Vec<char> = line.chars().collect();
        loop {
            let cur = chunks.last_mut().expect("chunks starts non-empty");
            let room = max.saturating_sub(cur.chars().count());
            if rest.len() < room {
                cur.extend(rest.iter());
                cur.push('\n');
                break;
            }
            if cur.is_empty() {
                cur.extend(rest.drain(..max.min(rest.len())));
                if rest.is_empty() {
                    break;
                }
            }
            chunks.push(String::new());
        }
    }
    chunks.retain(|c| !c.trim().is_empty());
    if chunks.is_empty() {
        chunks.push(String::new());
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_chunks_respects_the_limit_and_keeps_text() {
        let text = (0..50).map(|i| format!("line {i} {}", "x".repeat(i * 7))).collect::<Vec<_>>().join("\n");
        let chunks = split_chunks(&text, 300);
        assert!(chunks.len() > 1);
        assert!(chunks.iter().all(|c| c.chars().count() <= 301), "a chunk exceeds the limit");
        assert_eq!(chunks.concat().replace('\n', ""), text.replace('\n', ""));
        assert_eq!(split_chunks("short", 300), vec!["short\n".to_string()]);
        let long = split_chunks(&"y".repeat(700), 300);
        assert_eq!(long.iter().map(|c| c.trim().len()).collect::<Vec<_>>(), vec![300, 300, 100]);
    }

    #[test]
    fn clean_title_strips_decoration() {
        assert_eq!(clean_title("\n\"Quarterly planning sync.\"\nextra"), Some("Quarterly planning sync".into()));
        assert_eq!(clean_title("# **Roadmap review**"), Some("Roadmap review".into()));
        assert_eq!(clean_title("  \n "), None);
    }
}
