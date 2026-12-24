use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use vf_core::{
    Channel, ComputePref, FileJob, JobKind, JobState, LlmRequest, MeetingSegment, ModelFamily, ModelId, ModelRole,
    ModelSpec, Piece, RecordingId, Result, Speaker, SpeechEngine, SttOptions, SttResult, TextGenerator, TimedText,
};
use vf_meetings::{Job, JobOutput, JobQueue, JobUpdate, Speech, forget_pieces};

#[derive(Default)]
struct FakeEngine {
    calls: Mutex<Vec<(PathBuf, Channel)>>,
    active: AtomicUsize,
    max_active: AtomicUsize,
    /// The `from` of every call.
    from: Mutex<Vec<u64>>,
    /// Fails once, after this piece.
    dies_after: Mutex<Option<(Channel, u64)>>,
}

#[async_trait::async_trait]
impl SpeechEngine for FakeEngine {
    async fn transcribe_file(&self, job: FileJob, pieces: mpsc::UnboundedSender<Piece>) -> Result<SttResult> {
        self.calls.lock().unwrap().push((job.wav.clone(), job.ch));
        self.from.lock().unwrap().push(job.from);
        let n = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_active.fetch_max(n, Ordering::SeqCst);
        let _guard = Leave(&self.active);
        let name = job.wav.file_name().unwrap().to_str().unwrap();
        let (steps, pause) = if name.starts_with("slow") { (10_000, 10) } else { (40, 20) };
        let all = match job.ch {
            Channel::Left => vec![tt(0, 1_000, "hello from me"), tt(4_000, 5_000, "bye")],
            Channel::Right => vec![tt(500, 2_000, "hello from them")],
            Channel::Mono => vec![tt(0, 9_000, "just text")],
        };
        for i in job.from..=steps {
            let segments = all.get((i as usize).wrapping_sub(1)).cloned().into_iter().collect();
            let _ = pieces.send(Piece { upto: i, progress: i as f32 / steps as f32, segments });
            if self.dies_after.lock().unwrap().take_if(|at| *at == (job.ch, i)).is_some() {
                anyhow::bail!("the speech worker stopped");
            }
            tokio::time::sleep(Duration::from_millis(pause)).await;
        }
        if name.starts_with("broken") {
            anyhow::bail!("decoder exploded");
        }
        Ok(SttResult { text: String::new(), language: None, segments: all, timings: Default::default() })
    }
}

struct Leave<'a>(&'a AtomicUsize);
impl Drop for Leave<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct FakeLlm {
    requests: Mutex<Vec<LlmRequest>>,
}

#[async_trait::async_trait]
impl TextGenerator for FakeLlm {
    async fn complete(&self, req: LlmRequest) -> Result<String> {
        let reply = if req.system.starts_with("Write a short title") {
            "\"Launch planning.\"".to_string()
        } else if req.system.starts_with("You take notes") {
            format!("- part with {} chars", req.user.len())
        } else {
            "## Overview\nWe planned the launch.".to_string()
        };
        self.requests.lock().unwrap().push(req);
        Ok(reply)
    }
}

fn tt(start_ms: u64, end_ms: u64, text: &str) -> TimedText {
    TimedText { start_ms, end_ms, text: text.into() }
}

/// The queue writes pieces into the folder. In one that does not exist it must go on without them.
fn speech(pieces: PathBuf) -> Speech {
    let model = ModelSpec {
        id: ModelId("custom:fake".into()),
        name: "fake".into(),
        family: ModelFamily::Whisper,
        file: "fake.gguf".into(),
        url: String::new(),
        mirror: None,
        bytes: 0,
        sha256: String::new(),
        languages: vec![],
        vocabulary: false,
        word_timestamps: false,
        role: ModelRole::Default,
        gpu_recommended: false,
    };
    Speech { model, model_path: "fake.gguf".into(), compute: ComputePref::Cpu, pieces }
}

fn job(id: i64, kind: JobKind, file: &str, channels: u8) -> Job {
    Job {
        id: RecordingId(id),
        kind,
        audio_path: PathBuf::from(file),
        channels,
        opts: SttOptions::default(),
        speech: Some(speech(std::env::temp_dir().join("vf-jobs-no-such-folder"))),
        transcript: None,
        summary_prompt: None,
        want_title: false,
    }
}

fn next(rx: &mut mpsc::Receiver<JobUpdate>) -> JobUpdate {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match rx.try_recv() {
            Ok(u) => return u,
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(2)),
            Err(e) => panic!("no job update: {e}"),
        }
    }
}

fn until_terminal(rx: &mut mpsc::Receiver<JobUpdate>, id: i64, seen: &mut Vec<JobUpdate>) -> JobUpdate {
    loop {
        let u = next(rx);
        seen.push(u.clone());
        if u.id.0 == id && matches!(u.state, JobState::Done | JobState::Failed { .. } | JobState::Idle) {
            return u;
        }
    }
}

fn setup(llm: Option<Arc<FakeLlm>>) -> (Arc<FakeEngine>, JobQueue, mpsc::Receiver<JobUpdate>) {
    let engine = Arc::new(FakeEngine::default());
    let (tx, rx) = mpsc::channel(256);
    let q = JobQueue::new(engine.clone(), llm.map(|l| l as Arc<dyn TextGenerator>), tx);
    (engine, q, rx)
}

#[test]
fn stereo_transcription_merges_channels_with_throttled_progress() {
    let (engine, q, mut rx) = setup(None);
    let started = Instant::now();
    q.enqueue(job(1, JobKind::Transcribe, "meeting.wav", 2));
    let mut seen = Vec::new();
    let done = until_terminal(&mut rx, 1, &mut seen);
    let took = started.elapsed();
    assert_eq!(seen[0].state, JobState::Queued);
    assert_eq!(seen[1].state, JobState::Running { progress: 0.0 });
    let progress: Vec<f32> = seen
        .iter()
        .filter_map(|u| match u.state {
            JobState::Running { progress } => Some(progress),
            _ => None,
        })
        .collect();
    let max_updates = (took.as_millis() / 500) as usize + 2;
    assert!(progress.len() <= max_updates, "{} running updates in {took:?}", progress.len());
    assert!(progress.len() >= 2, "progress is reported");
    assert!(progress.windows(2).all(|w| w[0] <= w[1]) && progress.iter().all(|p| (0.0..=1.0).contains(p)));
    assert_eq!(
        done.output,
        Some(JobOutput::Transcript(vec![
            MeetingSegment { start_ms: 0, end_ms: 1_000, speaker: Speaker::Me, text: "hello from me".into() },
            MeetingSegment { start_ms: 500, end_ms: 2_000, speaker: Speaker::Them, text: "hello from them".into() },
            MeetingSegment { start_ms: 4_000, end_ms: 5_000, speaker: Speaker::Me, text: "bye".into() },
        ]))
    );
    let calls = engine.calls.lock().unwrap().clone();
    assert_eq!(calls, vec![("meeting.wav".into(), Channel::Left), ("meeting.wav".into(), Channel::Right)]);
}

#[test]
fn one_channel_has_no_known_speaker() {
    let (_, q, mut rx) = setup(None);
    q.enqueue(job(2, JobKind::Transcribe, "mono.wav", 1));
    let done = until_terminal(&mut rx, 2, &mut Vec::new());
    assert_eq!(
        done.output,
        Some(JobOutput::Transcript(vec![MeetingSegment {
            start_ms: 0,
            end_ms: 9_000,
            speaker: Speaker::Unknown,
            text: "just text".into()
        }]))
    );
}

#[test]
fn one_job_at_a_time_and_cancel_running_or_queued() {
    let (engine, q, mut rx) = setup(None);
    q.enqueue(job(1, JobKind::Transcribe, "slow-1.wav", 2));
    q.enqueue(job(2, JobKind::Transcribe, "slow-2.wav", 1));
    q.enqueue(job(3, JobKind::Transcribe, "fast-3.wav", 1));
    let mut seen = Vec::new();
    while seen.iter().filter(|u: &&JobUpdate| u.state == JobState::Queued).count() < 3 {
        seen.push(next(&mut rx));
    }
    q.cancel(RecordingId(2));
    q.cancel(RecordingId(1));
    let mut order = Vec::new();
    loop {
        let u = next(&mut rx);
        if matches!(u.state, JobState::Idle | JobState::Done | JobState::Failed { .. }) {
            order.push((u.id.0, u.state.clone()));
        }
        if u.id.0 == 3 && u.state == JobState::Done {
            break;
        }
    }
    assert_eq!(order, vec![(2, JobState::Idle), (1, JobState::Idle), (3, JobState::Done)]);
    assert_eq!(engine.max_active.load(Ordering::SeqCst), 1);
    let files: Vec<PathBuf> = engine.calls.lock().unwrap().iter().map(|c| c.0.clone()).collect();
    assert_eq!(files, vec![PathBuf::from("slow-1.wav"), PathBuf::from("fast-3.wav")]);
    assert_eq!(engine.active.load(Ordering::SeqCst), 0, "the cancelled transcription was dropped");
}

#[test]
fn a_transcript_goes_on_from_its_last_saved_piece() {
    let dir = std::env::temp_dir().join(format!("vf-jobs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (engine, q, mut rx) = setup(None);
    let mut j = job(8, JobKind::Transcribe, "meeting.wav", 2);
    j.speech = Some(speech(dir.clone()));
    // Stops in the left channel, then in the right one, then nowhere.
    for dies_after in [Some((Channel::Left, 1)), Some((Channel::Right, 1)), None] {
        *engine.dies_after.lock().unwrap() = dies_after;
        q.enqueue(j.clone());
        let end = until_terminal(&mut rx, 8, &mut Vec::new());
        let Some(_) = dies_after else {
            let Some(JobOutput::Transcript(segments)) = end.output else { panic!("{:?}", end.state) };
            let texts: Vec<&str> = segments.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(texts, ["hello from me", "hello from them", "bye"], "every piece once");
            break;
        };
        assert!(matches!(end.state, JobState::Failed { .. }));
    }
    assert_eq!(*engine.from.lock().unwrap(), [0, 1, 0, 1], "left, left again, right, right again");

    forget_pieces(&dir, RecordingId(8));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn engine_errors_fail_the_job() {
    let (_, q, mut rx) = setup(None);
    q.enqueue(job(4, JobKind::Transcribe, "broken.wav", 2));
    let done = until_terminal(&mut rx, 4, &mut Vec::new());
    match done.state {
        JobState::Failed { error } => assert!(error.contains("decoder exploded") && error.contains("Left"), "{error}"),
        s => panic!("expected failure, got {s:?}"),
    }
    assert_eq!(done.output, None);
}

#[test]
fn summary_needs_an_llm_and_map_reduces_long_transcripts() {
    let (_, q, mut rx) = setup(None);
    let mut j = job(5, JobKind::Summarize, "x.wav", 2);
    j.transcript = Some("Me: we ship friday".into());
    j.want_title = true;
    q.enqueue(j.clone());
    match until_terminal(&mut rx, 5, &mut Vec::new()).state {
        JobState::Failed { error } => assert!(error.contains("no AI provider"), "{error}"),
        s => panic!("expected failure, got {s:?}"),
    }

    let llm = Arc::new(FakeLlm::default());
    q.set_llm(Some(llm.clone()));
    q.enqueue(j.clone());
    let done = until_terminal(&mut rx, 5, &mut Vec::new());
    assert_eq!(
        done.output,
        Some(JobOutput::Summary {
            text: "## Overview\nWe planned the launch.".into(),
            title: Some("Launch planning".into())
        })
    );
    assert_eq!(llm.requests.lock().unwrap().len(), 2);

    llm.requests.lock().unwrap().clear();
    let line = "Them: the rollout needs a staging soak and a rollback plan before Friday.\n";
    j.transcript = Some(line.repeat(25_000 / line.len()));
    j.summary_prompt = Some("Summarize in pirate speak.".into());
    j.want_title = false;
    q.enqueue(j);
    let done = until_terminal(&mut rx, 5, &mut Vec::new());
    assert!(matches!(done.output, Some(JobOutput::Summary { title: None, .. })));
    let reqs = llm.requests.lock().unwrap().clone();
    let maps = reqs.iter().filter(|r| r.system.starts_with("You take notes")).count();
    assert_eq!((maps, reqs.len()), (3, 4), "three map calls, one reduce");
    assert!(reqs.iter().all(|r| r.user.len() <= 10_001));
    let reduce = reqs.last().unwrap();
    assert_eq!(reduce.system, "Summarize in pirate speak.");
    assert!(reduce.user.contains("Part 3 of 3"));
}

#[test]
fn summary_without_a_transcript_fails() {
    let (_, q, mut rx) = setup(Some(Arc::new(FakeLlm::default())));
    q.enqueue(job(6, JobKind::Summarize, "x.wav", 2));
    assert!(matches!(until_terminal(&mut rx, 6, &mut Vec::new()).state, JobState::Failed { .. }));
}

#[test]
fn is_idle_is_false_until_the_last_job_reports_terminal() {
    let (_engine, q, mut rx) = setup(None);
    assert!(q.is_idle());
    q.enqueue(job(1, JobKind::Transcribe, "a.wav", 1));
    q.enqueue(job(2, JobKind::Transcribe, "b.wav", 1));
    let mut seen = Vec::new();
    until_terminal(&mut rx, 1, &mut seen);
    assert!(!q.is_idle(), "job 2 is still queued or running when job 1 finishes");
    until_terminal(&mut rx, 2, &mut seen);
    assert!(q.is_idle(), "idle as soon as the last terminal update is received");
}

#[test]
fn enqueue_is_idempotent_per_recording_and_kind_while_queued_or_running() {
    let (engine, q, mut rx) = setup(None);
    assert!(q.enqueue(job(1, JobKind::Transcribe, "a.wav", 1)), "the first job is accepted");
    // Auto-transcribe queued it; the user presses Transcribe while it is queued or running.
    assert!(!q.enqueue(job(1, JobKind::Transcribe, "a.wav", 1)), "a duplicate is refused");
    assert!(q.enqueue(job(1, JobKind::Summarize, "a.wav", 1)), "another kind for the same recording is accepted");
    assert!(q.enqueue(job(2, JobKind::Transcribe, "b.wav", 1)), "another recording is accepted");
    let mut seen = Vec::new();
    until_terminal(&mut rx, 1, &mut seen);
    while !q.is_idle() {
        seen.push(next(&mut rx));
    }
    let done = |kind| seen.iter().filter(|u| u.id.0 == 1 && u.kind == kind && u.state == JobState::Done).count();
    assert_eq!(done(JobKind::Transcribe), 1, "one transcript for recording 1: {seen:?}");
    let calls: Vec<PathBuf> = engine.calls.lock().unwrap().iter().map(|c| c.0.clone()).collect();
    assert_eq!(calls, vec![PathBuf::from("a.wav"), PathBuf::from("b.wav")]);
    // Once the job is finished, transcribing again is a new job, not a duplicate.
    assert!(q.enqueue(job(1, JobKind::Transcribe, "a.wav", 1)));
    until_terminal(&mut rx, 1, &mut Vec::new());
}
