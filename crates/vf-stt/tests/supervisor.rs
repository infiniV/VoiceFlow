#![allow(clippy::print_stdout, reason = "harness = false test binary prints its own results")]
//! The supervisor against a scripted worker: this binary, started again as `stt-worker`. The audio is the script.
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use vf_core::{
    Channel, ComputePref, EngineInfo, FileJob, ModelFamily, ModelId, ModelRole, ModelSpec, Piece, SessionId,
    SpeechEngine, SttOptions, SttResult, TimedText,
};
use vf_stt::worker::{Decoded, Engine, Fault, RATE, Stopper};
use vf_stt::{Lane, Limits, Supervisor, TakeFile};

const GPU_FAULT_SAMPLE: f32 = 9.0;
/// ggml aborts the whole process on some memory errors instead of returning them.
const GPU_ABORT_SAMPLE: f32 = 8.0;
/// The decode never comes back, on any processor.
const HANG_SAMPLE: f32 = 7.0;
/// The process dies in the decode, on any processor.
const CRASH_SAMPLE: f32 = 6.0;
/// Each second of this takes 50 ms, and a stopper stops it.
const SLOW_SAMPLE: f32 = 5.0;
/// Nothing comes back for three seconds, unless a stopper stops it.
const STICKY_SAMPLE: f32 = 4.0;
/// A word that is not heard as long as there is more audio than voice around it.
const DROWNED_SAMPLE: f32 = 3.0;
/// The same, and the look that would find it takes three seconds, unless a stopper stops it.
const DROWNED_STICKY_SAMPLE: f32 = 2.0;
/// Fails or hangs only as long as the file named in the language option exists; the decode deletes it.
const ONCE: &str = "once:";

const FRAME: usize = 512;

const QUICK: Limits = Limits {
    tick: Duration::from_millis(50),
    ping: Duration::from_millis(1_000),
    decode: Duration::from_millis(500),
    load: Duration::from_millis(1_500),
    shaders: Duration::ZERO,
    leave: Duration::from_millis(500),
};

#[derive(Default)]
struct Fake {
    gpu: bool,
    stop: Arc<AtomicBool>,
    /// Has a voice gate, and hears two words a second.
    hears: bool,
    fed: usize,
}

fn hang() -> ! {
    loop {
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// True once per file: whoever deletes it has the accident.
fn first(path: &Path) -> bool {
    std::fs::remove_file(path).is_ok()
}

impl Engine for Fake {
    fn load(&mut self, spec: &ModelSpec, path: &Path, compute: ComputePref) -> Result<EngineInfo, Fault> {
        self.gpu = compute != ComputePref::Cpu;
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if self.gpu && name == "gpu-load-aborts.gguf" {
            std::process::exit(134);
        }
        if self.gpu && name == "gpu-is-full.gguf" {
            return Err(Fault { message: "out of device memory".into(), gpu: true });
        }
        if name == "hangs.gguf" || (name == "hangs-once.gguf" && first(path)) {
            hang();
        }
        self.hears = name == "hears.gguf";
        if name == "slow.gguf" {
            std::thread::sleep(Duration::from_millis(400));
        }
        let backend = if self.gpu { "vulkan:fake" } else { "cpu" };
        Ok(EngineInfo { model: spec.id.clone(), backend: backend.into(), load_ms: 1 })
    }
    fn decode(&mut self, pcm: &[f32], opts: &SttOptions, _: bool) -> Result<Decoded, Fault> {
        let accident =
            || opts.vocabulary.first().and_then(|v| v.strip_prefix(ONCE)).is_none_or(|p| first(Path::new(p)));
        if self.gpu && pcm.contains(&GPU_FAULT_SAMPLE) && accident() {
            return Err(Fault { message: "out of device memory".into(), gpu: true });
        }
        if self.gpu && pcm.contains(&GPU_ABORT_SAMPLE) {
            std::process::exit(134);
        }
        let voice = pcm.iter().filter(|v| **v > 0.05).count();
        if (pcm.contains(&DROWNED_SAMPLE) || pcm.contains(&DROWNED_STICKY_SAMPLE)) && voice * 3 < pcm.len() {
            return Ok(Decoded::default());
        }
        if (pcm.contains(&STICKY_SAMPLE) || pcm.contains(&DROWNED_STICKY_SAMPLE)) && accident() {
            for _ in 0..600 {
                if self.stop.load(Ordering::SeqCst) {
                    return Err(Fault::new("stopped"));
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        if self.hears {
            let words: Vec<String> = (0..pcm.len() * 2 / RATE).map(|i| format!("w{i}")).collect();
            return Ok(Decoded { text: words.join(" "), ..Default::default() });
        }
        if pcm.contains(&HANG_SAMPLE) && accident() {
            hang();
        }
        if pcm.contains(&CRASH_SAMPLE) && accident() {
            std::process::exit(1);
        }
        if pcm.contains(&SLOW_SAMPLE) {
            for _ in 0..pcm.len() / RATE {
                if self.stop.load(Ordering::SeqCst) {
                    return Err(Fault::new("stopped"));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        Ok(Decoded { text: format!("{} samples", pcm.len()), ..Default::default() })
    }
    fn vad_frame(&self) -> Option<usize> {
        self.hears.then_some(FRAME)
    }
    fn vad_feed(&mut self, pcm: &[f32]) -> Vec<f32> {
        self.fed += pcm.len();
        let frames = self.fed / FRAME;
        self.fed %= FRAME;
        vec![if pcm.iter().any(|v| *v > 0.05) { 1.0 } else { 0.0 }; frames]
    }
    fn vad_reset(&mut self) {}
    fn listener(&self) -> Result<Option<Box<dyn Engine>>, Fault> {
        Ok(self.hears.then(|| Box::new(Fake { hears: true, ..Default::default() }) as Box<dyn Engine>))
    }
    fn vad_spans(&mut self, _: &[f32]) -> Option<Vec<(usize, usize)>> {
        None
    }
    fn stopper(&self) -> Option<Stopper> {
        let stop = self.stop.clone();
        Some(Arc::new(move |on| stop.store(on, Ordering::SeqCst)))
    }
}

fn model(id: &str) -> ModelSpec {
    ModelSpec {
        id: ModelId(format!("custom:{id}")),
        name: id.into(),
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
    }
}

/// A folder for one test, and the workers it started: they must all be gone at the end.
struct World {
    dir: PathBuf,
    sup: Arc<Supervisor>,
    seen: Vec<u32>,
}

impl World {
    fn new(name: &str) -> World {
        let dir = std::env::temp_dir().join(format!("vf-stt-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sup = Supervisor::with_limits(std::env::current_exe().unwrap(), Handle::current(), QUICK);
        World { dir, sup: Arc::new(sup), seen: vec![] }
    }

    async fn load(&mut self, file: &str, compute: ComputePref) -> EngineInfo {
        let info = self.sup.load(&model("fake"), &self.dir.join(file), compute).await.unwrap();
        self.pid();
        info
    }

    fn pid(&mut self) -> u32 {
        let pid = self.sup.worker_pid().expect("a worker");
        self.seen.push(pid);
        pid
    }

    /// A file that makes the next accident happen, and the option that names it.
    fn once(&self, name: &str) -> SttOptions {
        let path = self.dir.join(name);
        std::fs::write(&path, "").unwrap();
        SttOptions { vocabulary: vec![format!("{ONCE}{}", path.display())], ..Default::default() }
    }

    fn wav(&self, name: &str, pcm: &[f32]) -> PathBuf {
        let path = self.dir.join(name);
        let (channels, sample_rate, sample_format) = (1, RATE as u32, hound::SampleFormat::Float);
        let spec = hound::WavSpec { channels, sample_rate, bits_per_sample: 32, sample_format };
        let mut w = hound::WavWriter::create(&path, spec).unwrap();
        pcm.iter().for_each(|v| w.write_sample(*v).unwrap());
        w.finalize().unwrap();
        path
    }

    fn take_file(&self, pcm: &[f32], opts: SttOptions) -> TakeFile {
        TakeFile {
            model: model("fake"),
            model_path: self.dir.join("fake.gguf"),
            compute: ComputePref::Cpu,
            wav: self.wav("take.wav", pcm),
            opts,
            lane: Lane::Live,
        }
    }

    fn meeting(&self, id: &str, pcm: &[f32], opts: SttOptions) -> FileJob {
        FileJob {
            model: model(id),
            model_path: self.dir.join(format!("{id}.gguf")),
            compute: ComputePref::Cpu,
            wav: self.wav(&format!("{id}.wav"), pcm),
            ch: Channel::Mono,
            opts,
            from: 0,
        }
    }

    fn start(&self, job: FileJob) -> Running {
        let (tx, pieces) = mpsc::unbounded_channel();
        let sup = self.sup.clone();
        Running { pieces, task: tokio::spawn(async move { sup.transcribe_file(job, tx).await }) }
    }

    async fn end(mut self) {
        self.seen.extend(self.sup.worker_pid());
        drop(self.sup);
        let t = Instant::now();
        while cfg!(target_os = "linux") && self.seen.iter().any(|p| alive(*p)) {
            assert!(t.elapsed() < Duration::from_secs(3), "a worker is left behind: {:?}", self.seen);
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        std::fs::remove_dir_all(&self.dir).unwrap();
    }
}

struct Running {
    pieces: mpsc::UnboundedReceiver<Piece>,
    task: tokio::task::JoinHandle<anyhow::Result<SttResult>>,
}

impl Running {
    async fn first_piece(&mut self) -> Piece {
        loop {
            let p = self.pieces.recv().await.expect("the job goes on");
            if p.upto > 0 {
                return p;
            }
        }
    }

    /// The result, once it is sure that the pieces say the same and nothing comes twice.
    async fn whole(mut self, samples: usize) -> SttResult {
        let r = self.task.await.unwrap().unwrap();
        self.pieces.close();
        let mut sent = Vec::new();
        while let Ok(p) = self.pieces.try_recv() {
            sent.extend(p.segments);
        }
        assert!(r.segments.ends_with(&sent), "{sent:?} of {:?}", r.segments);
        let said: usize = r.segments.iter().map(said).sum();
        assert_eq!(said, samples, "every sample once: {:?}", r.segments);
        r
    }
}

fn said(t: &TimedText) -> usize {
    t.text.split(' ').next().and_then(|n| n.parse().ok()).unwrap()
}

fn alive(pid: u32) -> bool {
    // A reaped child has no /proc entry; a zombie would show state Z.
    match std::fs::read_to_string(format!("/proc/{pid}/status")) {
        Ok(status) => !status.lines().any(|l| l.starts_with("State:") && l.contains('Z')),
        Err(_) => false,
    }
}

fn signal(pid: u32, signal: &str) {
    let pid = pid.to_string();
    let status = if cfg!(windows) {
        std::process::Command::new("taskkill").args(["/F", "/PID", &pid]).status()
    } else {
        std::process::Command::new("kill").args([signal, &pid]).status()
    };
    assert!(status.is_ok_and(|s| s.success()), "kill {signal} {pid}");
}

fn audio(seconds: usize, mark: f32) -> Vec<f32> {
    let mut pcm = vec![0.1; seconds * RATE];
    pcm[100] = mark;
    pcm
}

/// Audio that takes the fake 50 ms a second.
fn slow(seconds: usize) -> Vec<f32> {
    let mut pcm = audio(seconds, SLOW_SAMPLE);
    pcm.iter_mut().step_by(RATE).for_each(|v| *v = SLOW_SAMPLE);
    pcm
}

async fn feed(sup: &Supervisor, s: SessionId, pcm: &[f32]) -> anyhow::Result<()> {
    for c in pcm.chunks(1600) {
        sup.push(s, c.to_vec())?;
        tokio::task::yield_now().await;
    }
    Ok(())
}

async fn dictate(sup: &Supervisor, s: u64, pcm: &[f32], opts: SttOptions) -> anyhow::Result<String> {
    let s = SessionId(s);
    sup.begin(s, opts, false).await?;
    feed(sup, s, pcm).await?;
    Ok(sup.finish(s).await?.text)
}

/// What the take machine does: the live transcript, and the file when that fails.
async fn take(w: &World, s: u64, pcm: &[f32], opts: SttOptions) -> String {
    match dictate(&w.sup, s, pcm, opts.clone()).await {
        Ok(text) => text,
        Err(_) => {
            w.sup.give_up();
            w.sup.take_file(w.take_file(pcm, opts)).await.unwrap().text
        }
    }
}

fn plain() -> SttOptions {
    SttOptions::default()
}

async fn a_killed_worker_fails_the_take_at_once_and_the_file_has_it() {
    let mut w = World::new("killed");
    w.load("fake.gguf", ComputePref::Cpu).await;
    assert_eq!(dictate(&w.sup, 1, &audio(1, 0.1), plain()).await.unwrap(), "16000 samples");

    let (s, pcm) = (SessionId(2), audio(1, 0.1));
    w.sup.begin(s, plain(), false).await.unwrap();
    w.sup.push(s, pcm[..8_000].to_vec()).unwrap();
    let pid = w.pid();
    signal(pid, "-9");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(w.sup.push(s, pcm[8_000..].to_vec()).is_err(), "known while the user still talks");
    assert!(w.sup.finish(s).await.is_err());
    assert_eq!(w.sup.restarts(), 1);
    w.sup.give_up();
    assert_eq!(w.sup.take_file(w.take_file(&pcm, plain())).await.unwrap().text, "16000 samples");
    assert_ne!(w.pid(), pid);
    assert_eq!(dictate(&w.sup, 3, &audio(2, 0.1), plain()).await.unwrap(), "32000 samples");
    w.end().await;
}

async fn a_gpu_fault_costs_one_take_on_the_cpu() {
    let mut w = World::new("fault");
    assert_eq!(w.load("fake.gguf", ComputePref::Gpu).await.backend, "vulkan:fake");
    for (i, sample) in [GPU_FAULT_SAMPLE, GPU_ABORT_SAMPLE].into_iter().enumerate() {
        let i = i as u64;
        assert_eq!(take(&w, 2 * i + 1, &audio(1, sample), plain()).await, "16000 samples", "the take survives");
        assert_eq!(w.sup.info().unwrap().backend, "cpu", "this take ran on the CPU");
        assert_eq!(w.sup.restarts(), i as u32 + 1);
        w.pid();

        assert_eq!(dictate(&w.sup, 2 * i + 2, &audio(2, 0.1), plain()).await.unwrap(), "32000 samples");
        assert_eq!(w.sup.info().unwrap().backend, "vulkan:fake", "the next take is back on the GPU");
        assert_eq!(w.sup.restarts(), i as u32 + 1, "going back to the GPU is no crash");
        w.pid();
    }
    w.end().await;
}

async fn a_gpu_that_cannot_load_the_model_leaves_takes_on_the_cpu() {
    let mut w = World::new("gpu-load");
    assert_eq!(w.load("gpu-load-aborts.gguf", ComputePref::Auto).await.backend, "cpu");
    let pid = w.pid();
    assert_eq!(dictate(&w.sup, 1, &audio(1, 0.1), plain()).await.unwrap(), "16000 samples");
    assert_eq!(w.pid(), pid, "a driver that crashes on load is not tried before every take");
    assert_eq!(w.load("gpu-is-full.gguf", ComputePref::Auto).await.backend, "cpu", "one that says no costs one load");
    w.end().await;
}

async fn a_worker_that_hangs_while_loading_is_replaced() {
    let mut w = World::new("hang-load");
    std::fs::write(w.dir.join("hangs-once.gguf"), "").unwrap();
    let t = Instant::now();
    w.load("hangs-once.gguf", ComputePref::Cpu).await;
    assert!(t.elapsed() < Duration::from_secs(4), "{:?}", t.elapsed());
    assert_eq!(w.sup.restarts(), 1);
    assert_eq!(dictate(&w.sup, 1, &audio(1, 0.1), plain()).await.unwrap(), "16000 samples");

    let never = w.sup.load(&model("fake"), &w.dir.join("hangs.gguf"), ComputePref::Cpu).await;
    assert!(never.is_err(), "twice is enough");
    assert_eq!(w.sup.restarts(), 3);
    w.end().await;
}

async fn a_decode_that_hangs_costs_seconds() {
    let mut w = World::new("hang-decode");
    w.load("fake.gguf", ComputePref::Cpu).await;
    // Teaches the supervisor how fast this computer is.
    dictate(&w.sup, 1, &audio(4, 0.1), plain()).await.unwrap();
    let t = Instant::now();
    let text = take(&w, 2, &audio(4, HANG_SAMPLE), w.once("hang")).await;
    assert_eq!(text, "64000 samples");
    assert!(t.elapsed() < Duration::from_secs(4), "{:?}", t.elapsed());
    assert_eq!(w.sup.restarts(), 1);
    w.end().await;
}

async fn a_stopped_worker_is_found_while_the_user_talks() {
    let mut w = World::new("stopped");
    w.load("fake.gguf", ComputePref::Cpu).await;
    let (s, pcm) = (SessionId(1), audio(1, 0.1));
    w.sup.begin(s, plain(), false).await.unwrap();
    let pid = w.pid();
    signal(pid, "-STOP");
    let t = Instant::now();
    // Far more than a pipe holds: a full one must not make anybody wait.
    while w.sup.push(s, vec![0.1; RATE]).is_ok() {
        assert!(t.elapsed() < Duration::from_secs(3), "never noticed");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(w.sup.finish(s).await.is_err());
    w.sup.give_up();
    assert_eq!(w.sup.take_file(w.take_file(&pcm, plain())).await.unwrap().text, "16000 samples");
    w.end().await;
}

async fn a_meeting_goes_on_after_a_crash_from_its_last_piece() {
    let mut w = World::new("crash-piece");
    w.load("fake.gguf", ComputePref::Cpu).await;
    let mut pcm = audio(100, 0.1);
    pcm[60 * RATE] = CRASH_SAMPLE;
    let r = w.start(w.meeting("fake", &pcm, w.once("crash"))).whole(100 * RATE).await;
    assert_eq!((w.sup.restarts(), r.timings.audio_ms), (1, 100_000));

    let error = w.start(w.meeting("fake", &pcm, plain())).task.await.unwrap().unwrap_err();
    assert!(error.to_string().contains("twice"), "{error}");
    assert_eq!(w.sup.restarts(), 3, "one more try, then it fails");
    w.end().await;
}

async fn a_crash_with_both_lanes_busy_loses_neither() {
    let mut w = World::new("both");
    w.load("fake.gguf", ComputePref::Cpu).await;
    let mut job = w.start(w.meeting("fake", &audio(100, 0.1), plain()));
    job.first_piece().await;
    // The meeting stands still or is done by now; either way it may not notice the take.
    assert_eq!(take(&w, 1, &audio(5, CRASH_SAMPLE), w.once("crash")).await, "80000 samples");
    job.pieces.close();
    job.task.await.unwrap().unwrap();

    let slow = slow(100);
    let mut job = w.start(w.meeting("fake", &slow, plain()));
    let p = job.first_piece().await;
    let s = SessionId(2);
    w.sup.begin(s, plain(), false).await.unwrap();
    let pid = w.pid();
    signal(pid, "-9");
    assert!(feed_until_error(&w.sup, s).await);
    w.sup.give_up();
    let file = w.sup.take_file(w.take_file(&audio(3, 0.1), plain())).await.unwrap();
    assert_eq!(file.text, "48000 samples");
    let r = job.whole_after(p, 100 * RATE).await;
    assert_eq!(r.timings.audio_ms, 100_000);
    w.end().await;
}

async fn feed_until_error(sup: &Supervisor, s: SessionId) -> bool {
    for _ in 0..200 {
        if sup.push(s, vec![0.1; 160]).is_err() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    false
}

impl Running {
    /// [`Running::whole`] when a piece was already taken out.
    async fn whole_after(self, first: Piece, samples: usize) -> SttResult {
        let r = self.whole(samples).await;
        assert!(r.segments.starts_with(&first.segments));
        r
    }
}

async fn a_take_does_not_wait_for_a_meeting() {
    let mut w = World::new("lanes");
    w.load("fake.gguf", ComputePref::Cpu).await;
    // A chunk of 28 s takes 1.4 s.
    let slow = slow(140);
    let mut job = w.start(w.meeting("fake", &slow, plain()));
    let p = job.first_piece().await;
    let mut worst = Duration::ZERO;
    for i in 0..5 {
        let s = SessionId(i);
        w.sup.begin(s, plain(), false).await.unwrap();
        feed(&w.sup, s, &audio(1, 0.1)).await.unwrap();
        // The chunk that was running is still running.
        let t = Instant::now();
        assert_eq!(w.sup.finish(s).await.unwrap().text, "16000 samples");
        worst = worst.max(t.elapsed());
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    assert!(worst < Duration::from_millis(400), "{worst:?}");
    job.whole_after(p, 140 * RATE).await;
    assert_eq!(w.sup.restarts(), 0);
    w.end().await;
}

async fn a_meeting_waits_as_long_as_the_user_talks() {
    let mut w = World::new("waits");
    w.load("fake.gguf", ComputePref::Cpu).await;
    let slow = slow(100);
    let mut job = w.start(w.meeting("fake", &slow, plain()));
    let p = job.first_piece().await;
    let s = SessionId(1);
    w.sup.begin(s, plain(), false).await.unwrap();
    // Only the chunk that was running may still end, however long the machine takes for it.
    let _ = tokio::time::timeout(Duration::from_secs(6), job.pieces.recv()).await;
    tokio::time::sleep(Duration::from_millis(1_800)).await;
    assert!(job.pieces.try_recv().is_err(), "the meeting stands still");
    w.sup.cancel(s);
    let r = job.whole_after(p, 100 * RATE).await;
    assert_eq!((r.timings.audio_ms, w.sup.restarts()), (100_000, 0));
    w.end().await;
}

async fn a_late_answer_of_a_dropped_job_reaches_nobody() {
    let mut w = World::new("late");
    w.load("fake.gguf", ComputePref::Cpu).await;
    let slow = slow(100);
    let job = w.start(w.meeting("fake", &slow, plain()));
    tokio::time::sleep(Duration::from_millis(300)).await;
    job.task.abort();
    assert!(job.task.await.unwrap_err().is_cancelled());
    // Its running chunk ends during this one, which must see only its own.
    w.start(w.meeting("fake", &audio(40, 0.1), plain())).whole(40 * RATE).await;
    assert_eq!(dictate(&w.sup, 1, &audio(1, 0.1), plain()).await.unwrap(), "16000 samples");
    assert_eq!(w.sup.restarts(), 0);
    w.end().await;
}

async fn an_unload_that_races_a_key_press_loses_nothing() {
    let mut w = World::new("race");
    w.load("fake.gguf", ComputePref::Cpu).await;
    for i in 0..30 {
        let sup = w.sup.clone();
        let unload = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_micros(i * 100)).await;
            sup.unload().await;
        });
        assert_eq!(dictate(&w.sup, i, &audio(1, 0.1), plain()).await.unwrap(), "16000 samples", "round {i}");
        unload.await.unwrap();
        w.seen.extend(w.sup.worker_pid());
    }
    assert_eq!(w.sup.restarts(), 0);
    w.end().await;
}

async fn new_settings_during_a_take_leave_it_one_outcome() {
    let mut w = World::new("settings");
    w.load("fake.gguf", ComputePref::Cpu).await;
    let slow = slow(100);
    let mut job = w.start(w.meeting("fake", &slow, plain()));
    let p = job.first_piece().await;
    let (s, pcm) = (SessionId(1), audio(1, 0.1));
    w.sup.begin(s, plain(), false).await.unwrap();
    feed(&w.sup, s, &pcm).await.unwrap();
    assert_eq!(w.load("fake.gguf", ComputePref::Gpu).await.backend, "vulkan:fake", "the running worker changed");
    assert!(w.sup.finish(s).await.is_err(), "the new worker never heard this take");
    assert_eq!(w.sup.take_file(w.take_file(&pcm, plain())).await.unwrap().text, "16000 samples");
    job.whole_after(p, 100 * RATE).await;
    assert_eq!(w.sup.restarts(), 0, "nothing failed");
    w.end().await;
}

async fn a_meeting_with_another_model_leaves_the_first_one_loaded() {
    let mut w = World::new("two");
    w.load("fake.gguf", ComputePref::Cpu).await;
    let pid = w.pid();
    let slow = slow(60);
    let job = w.start(w.meeting("slow", &slow, plain()));
    // While the other model loads.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let t = Instant::now();
    assert_eq!(dictate(&w.sup, 1, &audio(1, 0.1), plain()).await.unwrap(), "16000 samples");
    assert!(t.elapsed() < Duration::from_millis(300), "{:?}", t.elapsed());
    w.sup.unload().await;
    assert_eq!((w.sup.info(), w.sup.is_running()), (None, true), "beside a job only the unused model goes");
    job.whole(60 * RATE).await;
    assert_eq!(w.pid(), pid);
    assert_eq!(dictate(&w.sup, 2, &audio(1, 0.1), plain()).await.unwrap(), "16000 samples");
    w.sup.unload().await;
    assert!(!w.sup.is_running(), "nobody uses the second model any more");
    w.end().await;
}

async fn unload_stops_the_worker_and_the_next_take_starts_one() {
    let mut w = World::new("unload");
    assert!(
        w.start(FileJob { model_path: "/nothing".into(), ..w.meeting("fake", &audio(3, 0.1), plain()) })
            .task
            .await
            .is_ok()
    );
    let info = w.load("fake.gguf", ComputePref::Cpu).await;
    assert_eq!(w.sup.info(), Some(info));
    let pid = w.pid();
    w.sup.unload().await;
    assert_eq!((w.sup.info(), w.sup.worker_pid(), w.sup.is_running()), (None, None, false));
    assert!(!cfg!(target_os = "linux") || !alive(pid), "worker {pid} is gone");
    w.sup.unload().await;
    assert_eq!(dictate(&w.sup, 1, &audio(1, 0.1), plain()).await.unwrap(), "16000 samples");
    assert_ne!(w.pid(), pid);
    assert_eq!(w.sup.restarts(), 0, "a reload after unload is not a crash");
    w.end().await;
}

/// Feeds `pcm` at twice the speed of speech, and returns the words that came meanwhile.
async fn talk(sup: &Supervisor, s: SessionId, pcm: &[f32], opts: SttOptions, words: bool) -> String {
    let mut heard = sup.words();
    sup.begin(s, opts, words).await.unwrap();
    for c in pcm.chunks(1600) {
        sup.push(s, c.to_vec()).unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let mut out = String::new();
    while let Ok((of, text)) = heard.try_recv() {
        assert_eq!(of, s);
        out += &text;
    }
    out
}

async fn words_come_while_the_user_talks_and_the_text_is_the_same() {
    let mut w = World::new("words");
    w.load("hears.gguf", ComputePref::Cpu).await;
    let pcm = audio(4, 0.1);
    let shown = talk(&w.sup, SessionId(1), &pcm, plain(), true).await;
    let text = w.sup.finish(SessionId(1)).await.unwrap().text;
    assert!(shown.starts_with(" w0 w1 w2") && text.starts_with(shown.trim()), "{shown:?} of {text:?}");
    assert_eq!(talk(&w.sup, SessionId(2), &pcm, plain(), false).await, "", "nobody asked");
    assert_eq!(w.sup.finish(SessionId(2)).await.unwrap().text, text);
    assert_eq!(talk(&w.sup, SessionId(3), &vec![0.01; 4 * RATE], plain(), true).await, "", "nobody speaks");
    w.sup.cancel(SessionId(3));
    w.end().await;
}

async fn a_release_stops_a_look_at_once() {
    let mut w = World::new("release");
    w.load("hears.gguf", ComputePref::Cpu).await;
    let pcm = audio(2, STICKY_SAMPLE);
    for (i, end) in ["release", "late", "cancel"].into_iter().enumerate() {
        let s = SessionId(i as u64);
        let opts = w.once(end);
        talk(&w.sup, s, &pcm, opts, true).await;
        assert!(!w.dir.join(end).exists(), "a look is under way");
        let t = Instant::now();
        match end {
            "release" => w.sup.hush(s),
            "cancel" => w.sup.cancel(s),
            _ => {}
        }
        if end == "cancel" {
            assert_eq!(dictate(&w.sup, 9, &audio(1, 0.1), plain()).await.unwrap(), "w0 w1", "the next take");
        } else {
            assert_eq!(w.sup.finish(s).await.unwrap().text, "w0 w1 w2 w3", "{end}");
        }
        assert!(t.elapsed() < Duration::from_millis(150), "{end}: {:?}", t.elapsed());
    }
    assert_eq!(w.sup.restarts(), 0);
    w.end().await;
}

async fn a_look_that_fails_costs_only_the_words() {
    let mut w = World::new("look-fails");
    assert_eq!(w.load("hears.gguf", ComputePref::Gpu).await.backend, "vulkan:fake");
    let opts = w.once("fault");
    assert_eq!(talk(&w.sup, SessionId(1), &audio(3, GPU_FAULT_SAMPLE), opts, true).await, "");
    assert!(!w.dir.join("fault").exists(), "a look had the fault");
    assert_eq!(w.sup.finish(SessionId(1)).await.unwrap().text, "w0 w1 w2 w3 w4 w5");
    assert_eq!((w.sup.restarts(), w.sup.info().unwrap().backend.as_str()), (0, "vulkan:fake"));
    w.end().await;
}

/// One second of a voice in the middle of `seconds` of quiet.
fn drowned(seconds: usize, mark: f32) -> Vec<f32> {
    let mut pcm = vec![0.0; seconds * RATE];
    pcm[RATE * seconds / 2..][..RATE].copy_from_slice(&audio(1, mark));
    pcm
}

async fn a_drowned_word_is_found_and_the_look_for_it_stops_at_once() {
    let mut w = World::new("drowned");
    w.load("hears.gguf", ComputePref::Cpu).await;
    let word = drowned(6, DROWNED_SAMPLE);
    let found = dictate(&w.sup, 1, &word, plain()).await.unwrap();
    assert!(found.starts_with("w0 w1"), "{found:?}");
    let file = TakeFile { model: model("hears"), model_path: w.dir.join("hears.gguf"), ..w.take_file(&word, plain()) };
    assert_eq!(w.sup.take_file(file.clone()).await.unwrap().text, found, "from its file");

    // The user cancels while the second look runs: the next take has the worker at once.
    for (i, end) in ["cancel", "next"].into_iter().enumerate() {
        let s = SessionId(10 + i as u64);
        let opts = w.once(end);
        w.sup.begin(s, opts, false).await.unwrap();
        feed(&w.sup, s, &drowned(6, DROWNED_STICKY_SAMPLE)).await.unwrap();
        let asked = tokio::spawn({
            let sup = w.sup.clone();
            async move { sup.finish(s).await }
        });
        while w.dir.join(end).exists() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let t = Instant::now();
        if end == "cancel" {
            w.sup.cancel(s);
            assert_eq!(asked.await.unwrap().unwrap().text, "", "nothing was found yet");
            assert!(t.elapsed() < Duration::from_millis(150), "{end}: {:?}", t.elapsed());
        } else {
            assert_eq!(dictate(&w.sup, 20, &audio(1, 0.1), plain()).await.unwrap(), "w0 w1", "the next take");
            assert!(t.elapsed() < Duration::from_millis(150), "{end}: {:?}", t.elapsed());
            assert_eq!(asked.await.unwrap().unwrap().text, "");
        }
    }

    // From history: the look gives way to a take, and comes again after it.
    let opts = w.once("history");
    let wav = w.wav("sticky.wav", &drowned(6, DROWNED_STICKY_SAMPLE));
    let retry = tokio::spawn({
        let (sup, file) = (w.sup.clone(), TakeFile { lane: Lane::Batch, wav, opts, ..file });
        async move { sup.take_file(file).await }
    });
    while w.dir.join("history").exists() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let t = Instant::now();
    assert_eq!(dictate(&w.sup, 30, &audio(1, 0.1), plain()).await.unwrap(), "w0 w1");
    assert!(t.elapsed() < Duration::from_millis(150), "{:?}", t.elapsed());
    assert_eq!(retry.await.unwrap().unwrap().text, found);
    assert_eq!(w.sup.restarts(), 0);
    w.end().await;
}

type Test = std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>;

macro_rules! tests {
    ($($name:ident),+ $(,)?) => { vec![$((stringify!($name), Box::pin($name()) as Test)),+] };
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("stt-worker") {
        let make = || Box::<Fake>::default() as Box<dyn Engine>;
        // A worker that hangs must not outlive the test that lost it.
        let gone = || std::process::exit(0);
        std::process::exit(vf_stt::serve::serve(Arc::new(make), std::io::stdin(), std::io::stdout(), gone));
    }
    let filter = std::env::args().skip(1).find(|a| !a.starts_with('-'));
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let tests = tests![
        a_killed_worker_fails_the_take_at_once_and_the_file_has_it,
        a_gpu_fault_costs_one_take_on_the_cpu,
        a_gpu_that_cannot_load_the_model_leaves_takes_on_the_cpu,
        a_worker_that_hangs_while_loading_is_replaced,
        a_decode_that_hangs_costs_seconds,
        a_stopped_worker_is_found_while_the_user_talks,
        a_meeting_goes_on_after_a_crash_from_its_last_piece,
        a_crash_with_both_lanes_busy_loses_neither,
        a_take_does_not_wait_for_a_meeting,
        a_meeting_waits_as_long_as_the_user_talks,
        a_late_answer_of_a_dropped_job_reaches_nobody,
        an_unload_that_races_a_key_press_loses_nothing,
        new_settings_during_a_take_leave_it_one_outcome,
        a_meeting_with_another_model_leaves_the_first_one_loaded,
        unload_stops_the_worker_and_the_next_take_starts_one,
        words_come_while_the_user_talks_and_the_text_is_the_same,
        a_release_stops_a_look_at_once,
        a_look_that_fails_costs_only_the_words,
        a_drowned_word_is_found_and_the_look_for_it_stops_at_once,
    ];
    // `kill -STOP` has no counterpart on Windows.
    let chosen = |name: &str| {
        filter.as_deref().is_none_or(|f| name.contains(f)) && !(cfg!(windows) && name.contains("stopped_worker"))
    };
    let four = Arc::new(tokio::sync::Semaphore::new(4));
    let running: Vec<_> = tests
        .into_iter()
        .filter(|(name, _)| chosen(name))
        .map(|(name, test)| {
            let four = four.clone();
            let run = async move {
                let _one = four.acquire_owned().await;
                let t = Instant::now();
                tokio::time::timeout(Duration::from_secs(60), test).await.expect("in time");
                t.elapsed().as_millis()
            };
            (name, rt.spawn(run))
        })
        .collect();
    let (mut ran, mut failed) = (0, 0);
    for (name, test) in running {
        ran += 1;
        match rt.block_on(test) {
            Ok(ms) => println!("test {name} ... ok ({ms} ms)"),
            Err(_) => {
                failed += 1;
                println!("test {name} ... FAILED");
            }
        }
    }
    println!("test result: {}. {} passed; {failed} failed", if failed == 0 { "ok" } else { "FAILED" }, ran - failed);
    std::process::exit(i32::from(failed > 0));
}
