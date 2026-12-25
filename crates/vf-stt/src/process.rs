//! One speech worker process: who waits for which answer, and when it counts as stuck.
use crate::protocol::{self, JobId, Key, Lane, Request, Response, What};
use anyhow::{Context, Result, anyhow};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::runtime::Handle;
use tokio::sync::{Notify, broadcast, mpsc, watch};
use tokio::task::JoinHandle;
use vf_core::{ComputePref, EngineInfo, ModelId, ModelSpec, Piece, SessionId, SttOptions, SttResult};

/// How long the worker may be silent. Time is counted in ticks, so a computer that was asleep blames nobody.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub tick: Duration,
    /// Without an answer to a ping. The worker answers them during a decode too.
    pub ping: Duration,
    /// For any decode. The time its audio may take comes on top.
    pub decode: Duration,
    /// To load a model. The time to read the file comes on top.
    pub load: Duration,
    /// On top of `load`, until the GPU has loaded a model once: a new build compiles its shaders then.
    pub shaders: Duration,
    /// To leave when asked.
    pub leave: Duration,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            tick: Duration::from_millis(250),
            ping: Duration::from_secs(3),
            decode: Duration::from_secs(4),
            load: Duration::from_secs(15),
            shaders: Duration::from_secs(90),
            leave: Duration::from_secs(1),
        }
    }
}

/// The longest audio of one decode, in seconds.
const LONGEST: f32 = 28.0;
/// The second look at audio without a voice adds up to this much, in seconds.
const SECOND_LOOK: f32 = 6.0;
/// A chunk of a meeting that a take interrupts stops within its first half.
const INTERRUPTED: f32 = 14.0;
/// A slow disk, in bytes a second.
const DISK: f32 = 40e6;
/// Finding the speech in a file goes at least at ten times its speed. 16 kHz, 16 bit, one channel.
const LISTEN: f32 = 32_000.0 * 10.0;

fn bytes(path: &Path) -> f32 {
    std::fs::metadata(path).map_or(0.0, |m| m.len() as f32)
}

/// Why a process is no longer used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// We told it to go.
    Asked,
    /// The GPU failed.
    Fault,
    Crashed,
    Hung,
}

impl std::fmt::Display for End {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            End::Asked => "the speech worker was replaced",
            End::Fault => "the graphics card failed",
            End::Crashed => "the speech worker stopped",
            End::Hung => "the speech worker did not answer",
        })
    }
}

#[derive(Debug)]
pub enum Answer {
    Loaded(EngineInfo),
    Piece(Piece),
    Final(SttResult),
    Failed { message: String, gpu: bool },
}

/// Ends without a last answer when the process does.
pub type Answers = mpsc::UnboundedReceiver<Answer>;

/// What someone waits for, with what it may take beyond the fixed part.
#[derive(Debug, Clone, Copy)]
enum Wait {
    Load(Duration),
    /// The end of a take of this many samples.
    Take(usize),
    File {
        lane: Lane,
        /// Reading the file, until the first answer.
        read: Duration,
        /// A second try gets more time, for a computer slower than we thought.
        patience: f32,
    },
}

struct Route {
    tx: mpsc::UnboundedSender<Answer>,
    wait: Wait,
    waited: Duration,
}

struct Book {
    over: Option<End>,
    to_worker: mpsc::UnboundedSender<Vec<u8>>,
    routes: HashMap<Key, Route>,
    models: HashMap<ModelId, EngineInfo>,
    /// Stays loaded without a user.
    main: Option<ModelId>,
    users: HashMap<ModelId, usize>,
    /// The take that is being recorded, and its samples so far.
    holds: Option<(SessionId, usize)>,
    /// A model may be on the GPU.
    gpu: bool,
    /// Seconds one second of audio may take.
    pace: f32,
    unanswered: Duration,
}

impl Book {
    fn send(&self, req: &Request) -> Result<(), End> {
        if let Some(end) = self.over {
            return Err(end);
        }
        match protocol::encode(req) {
            // An error here means the process just ended, and the reader is about to say so.
            Ok(frame) => drop(self.to_worker.send(frame)),
            Err(e) => log::error!("stt: a request that can't be sent: {e}"),
        }
        Ok(())
    }

    fn ask(&mut self, key: Key, wait: Wait, req: &Request) -> Result<Answers, End> {
        self.send(req)?;
        let (tx, answers) = mpsc::unbounded_channel();
        self.routes.insert(key, Route { tx, wait, waited: Duration::ZERO });
        Ok(answers)
    }

    /// Everyone who waits learns of it at once. The first reason counts.
    fn end(&mut self, how: End) {
        if self.over.is_some() {
            return;
        }
        if how == End::Asked {
            let _ = self.send(&Request::Shutdown);
        }
        self.over = Some(how);
        self.routes.clear();
        self.models.clear();
        self.holds = None;
    }

    fn live(&self) -> bool {
        let live = |r: &Route| matches!(r.wait, Wait::Take(_) | Wait::File { lane: Lane::Live, .. });
        self.holds.is_some() || self.routes.values().any(live)
    }

    fn idle(&self) -> bool {
        self.holds.is_none() && self.routes.is_empty() && self.users.is_empty()
    }

    fn batch(&self) -> bool {
        self.routes.values().any(|r| matches!(r.wait, Wait::File { lane: Lane::Batch, .. }))
    }

    fn limit(&self, wait: Wait, limits: &Limits) -> Duration {
        let interrupted = if self.batch() { INTERRUPTED } else { 0.0 };
        let audio = |seconds: f32| limits.decode + Duration::from_secs_f32(self.pace * seconds);
        match wait {
            Wait::Load(d) => limits.load + d,
            Wait::Take(samples) => {
                audio((samples as f32 / vf_core::SAMPLE_RATE as f32).min(LONGEST) + SECOND_LOOK + interrupted)
            }
            Wait::File { lane: Lane::Live, read, patience } => {
                audio((LONGEST + SECOND_LOOK) * patience + interrupted) + read
            }
            Wait::File { lane: Lane::Batch, read, patience } => audio(2.0 * LONGEST * patience) + read,
        }
    }

    /// Adds one tick to every wait. True when the worker is stuck.
    fn tick(&mut self, limits: &Limits) -> bool {
        self.unanswered += limits.tick;
        if self.unanswered >= limits.ping {
            return true;
        }
        let live = self.live();
        for r in self.routes.values_mut() {
            // A file gives way to a take, so its silence means nothing then.
            if !(live && matches!(r.wait, Wait::File { lane: Lane::Batch, .. })) {
                r.waited += limits.tick;
            }
        }
        self.routes.values().any(|r| r.waited >= self.limit(r.wait, limits))
    }

    /// The decoding thread did something. A model loads on another one.
    fn progress(&mut self) {
        for r in self.routes.values_mut().filter(|r| !matches!(r.wait, Wait::Load(_))) {
            r.waited = Duration::ZERO;
        }
    }

    fn learn(&mut self, r: &SttResult) {
        let t = &r.timings;
        if t.audio_ms >= 3_000 {
            self.pace = (3.0 * t.decode_ms as f32 / t.audio_ms as f32).clamp(0.1, 6.0);
        }
    }

    fn answer(&mut self, of: &Key, answer: Answer) {
        // Nobody: the job was dropped, and this is a late answer.
        if let Some(r) = self.routes.remove(of) {
            let _ = r.tx.send(answer);
        }
    }

    /// False when the GPU failed.
    fn receive(&mut self, r: Response, words: &broadcast::Sender<(SessionId, String)>) -> bool {
        if self.over.is_some() {
            return true;
        }
        self.unanswered = Duration::ZERO;
        match r {
            Response::Pong => {}
            Response::Loaded(info) => {
                self.models.insert(info.model.clone(), info.clone());
                let loading = |r: &Route| matches!(r.wait, Wait::Load(_));
                self.answer(&Key::Model(info.model.clone()), Answer::Loaded(info));
                self.gpu = self.models.values().any(on_gpu) || (self.gpu && self.routes.values().any(loading));
            }
            Response::Going => self.progress(),
            Response::Words { s, text } => {
                let _ = words.send((s, text));
            }
            Response::Piece { job, piece } => {
                self.progress();
                if let Some(r) = self.routes.get_mut(&Key::Job(job)) {
                    if let Wait::File { read, .. } = &mut r.wait {
                        *read = Duration::ZERO;
                    }
                    let _ = r.tx.send(Answer::Piece(piece));
                }
            }
            Response::Final { of, result } => {
                self.progress();
                self.learn(&result);
                self.answer(&of, Answer::Final(result));
            }
            Response::Failed { of, message, gpu_fault } => {
                self.progress();
                if gpu_fault && !matches!(of, Key::Model(_)) {
                    log::warn!("stt: the GPU failed: {message}");
                    return false;
                }
                self.answer(&of, Answer::Failed { message, gpu: gpu_fault });
            }
        }
        true
    }
}

fn on_gpu(info: &EngineInfo) -> bool {
    info.backend != "cpu"
}

struct Shared {
    book: Mutex<Book>,
    ended: Notify,
}

impl Shared {
    fn book(&self) -> MutexGuard<'_, Book> {
        self.book.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn end(&self, how: End) {
        self.book().end(how);
        self.ended.notify_one();
    }
}

pub struct Process {
    shared: Arc<Shared>,
    pid: Option<u32>,
    limits: Limits,
    /// One load of a model at a time. Two models load beside each other.
    loads: Mutex<HashMap<ModelId, Arc<tokio::sync::Mutex<()>>>>,
    gone: watch::Receiver<bool>,
}

impl Drop for Process {
    fn drop(&mut self) {
        self.shared.end(End::Asked);
    }
}

/// Why a model is not loaded.
pub enum NotLoaded {
    Ended(End),
    Failed { message: String, gpu: bool },
}

impl Process {
    pub fn spawn(
        exe: &Path,
        rt: &Handle,
        limits: Limits,
        main: Option<ModelId>,
        words: broadcast::Sender<(SessionId, String)>,
    ) -> Result<Process> {
        let _in = rt.enter();
        let mut child = Command::new(exe)
            .arg("stt-worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("spawn {} stt-worker", exe.display()))?;
        let pid = child.id();
        let stdin = child.stdin.take().context("worker stdin")?;
        let stdout = child.stdout.take().context("worker stdout")?;
        let (to_worker, frames) = mpsc::unbounded_channel();
        let book = Book {
            over: None,
            to_worker,
            routes: HashMap::new(),
            models: HashMap::new(),
            main,
            users: HashMap::new(),
            holds: None,
            gpu: false,
            pace: 1.0,
            unanswered: Duration::ZERO,
        };
        let shared = Arc::new(Shared { book: Mutex::new(book), ended: Notify::new() });
        let (is_gone, gone) = watch::channel(false);
        // On a task of its own: a stopped worker leaves its pipe full, and no caller may wait for that.
        let writer = rt.spawn(write(stdin, frames));
        let reader = rt.spawn(read(stdout, shared.clone(), words));
        let watched = shared.clone();
        rt.spawn(async move {
            watch(child, reader, &watched, limits).await;
            writer.abort();
            let _ = is_gone.send(true);
        });
        Ok(Process { shared, pid, limits, loads: Mutex::default(), gone })
    }

    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    pub fn over(&self) -> Option<End> {
        self.shared.book().over
    }

    pub fn end(&self, how: End) {
        self.shared.end(how);
    }

    /// Waits until the process has left the system.
    pub async fn gone(&self) {
        let _ = self.gone.clone().wait_for(|gone| *gone).await;
    }

    pub fn info(&self, model: &ModelId) -> Option<EngineInfo> {
        self.shared.book().models.get(model).cloned()
    }

    /// It has a model on the GPU, or died while it had.
    pub fn on_gpu(&self) -> bool {
        self.shared.book().gpu
    }

    /// A take is recorded.
    pub fn holds(&self) -> bool {
        self.shared.book().holds.is_some()
    }

    /// Someone waits for a take.
    pub fn live(&self) -> bool {
        self.shared.book().live()
    }

    /// Ends an idle process. In a busy one only the main model goes, if nobody uses it. True when something went.
    pub fn unload(&self) -> bool {
        let mut book = self.shared.book();
        if book.over.is_some() {
            return false;
        }
        if book.idle() {
            book.end(End::Asked);
            self.shared.ended.notify_one();
            return true;
        }
        let Some(main) = book.main.clone().filter(|m| book.holds.is_none() && !book.users.contains_key(m)) else {
            return false;
        };
        book.models.remove(&main).is_some_and(|_| book.send(&Request::Free { model: main }).is_ok())
    }

    pub async fn load(
        &self,
        spec: &ModelSpec,
        path: &Path,
        compute: ComputePref,
        shaders: bool,
    ) -> Result<EngineInfo, NotLoaded> {
        let one = self.loads.lock().unwrap_or_else(|e| e.into_inner()).entry(spec.id.clone()).or_default().clone();
        let _one = one.lock().await;
        let mut answers = {
            let mut book = self.shared.book();
            if let Some(info) = book.models.get(&spec.id) {
                return Ok(info.clone());
            }
            let gpu = compute != ComputePref::Cpu;
            let mut wait = Duration::from_secs_f32(bytes(path) / DISK);
            if gpu && shaders {
                wait += self.limits.shaders;
            }
            let req = Request::Load { spec: spec.clone(), path: path.into(), compute };
            let answers = book.ask(Key::Model(spec.id.clone()), Wait::Load(wait), &req).map_err(NotLoaded::Ended)?;
            book.gpu |= gpu;
            answers
        };
        match answers.recv().await {
            Some(Answer::Loaded(info)) => Ok(info),
            Some(Answer::Failed { message, gpu }) => Err(NotLoaded::Failed { message, gpu }),
            Some(_) => Err(NotLoaded::Failed { message: "unexpected answer to a load".into(), gpu: false }),
            None => Err(NotLoaded::Ended(self.over().unwrap_or(End::Crashed))),
        }
    }

    pub fn begin(&self, s: SessionId, model: &ModelId, opts: SttOptions, words: bool) -> Result<(), End> {
        let mut book = self.shared.book();
        book.send(&Request::Begin { s, model: model.clone(), opts, words })?;
        book.holds = Some((s, 0));
        Ok(())
    }

    pub fn push(&self, s: SessionId, pcm: Vec<f32>) -> Result<()> {
        let mut book = self.shared.book();
        let more = pcm.len();
        book.send(&Request::Push { s, pcm }).map_err(|end| anyhow!("{end}"))?;
        match &mut book.holds {
            Some((held, samples)) if *held == s => *samples += more,
            _ => return Err(anyhow!("no take {}", s.0)),
        }
        Ok(())
    }

    pub fn hush(&self, s: SessionId) {
        let book = self.shared.book();
        if book.holds.is_some_and(|(held, _)| held == s) {
            let _ = book.send(&Request::Hush { s });
        }
    }

    pub fn finish(&self, s: SessionId) -> Result<Answers> {
        let mut book = self.shared.book();
        if let Some(end) = book.over {
            return Err(anyhow!("{end}"));
        }
        let (_, samples) = book.holds.take_if(|(held, _)| *held == s).with_context(|| format!("no take {}", s.0))?;
        book.ask(Key::Take(s), Wait::Take(samples), &Request::Finish { s }).map_err(|end| anyhow!("{end}"))
    }

    /// Also after [`Process::finish`]: the worker may still look again for words that nobody wants now.
    pub fn cancel(&self, s: SessionId) {
        let mut book = self.shared.book();
        let held = book.holds.take_if(|(held, _)| *held == s).is_some();
        if held || book.routes.contains_key(&Key::Take(s)) {
            let _ = book.send(&Request::Cancel { s });
        }
    }
}

/// A model that stays loaded while this lives.
pub struct Using {
    process: Arc<Process>,
    model: ModelId,
}

impl Using {
    pub fn new(process: Arc<Process>, model: ModelId) -> Using {
        *process.shared.book().users.entry(model.clone()).or_default() += 1;
        Using { process, model }
    }

    pub fn process(&self) -> &Arc<Process> {
        &self.process
    }

    pub fn file(
        self,
        job: JobId,
        wav: PathBuf,
        what: What,
        lane: Lane,
        opts: SttOptions,
        patience: f32,
    ) -> Result<File, End> {
        let read = Duration::from_secs_f32(bytes(&wav) / LISTEN);
        let req = Request::File { job, model: self.model.clone(), wav, what, lane, opts };
        let wait = Wait::File { lane, read, patience };
        let answers = self.process.shared.book().ask(Key::Job(job), wait, &req)?;
        Ok(File { job, answers, using: self })
    }
}

impl Drop for Using {
    fn drop(&mut self) {
        let mut book = self.process.shared.book();
        let Some(n) = book.users.get_mut(&self.model) else { return };
        *n -= 1;
        if *n > 0 {
            return;
        }
        book.users.remove(&self.model);
        if book.main.as_ref() != Some(&self.model) && book.models.remove(&self.model).is_some() {
            let _ = book.send(&Request::Free { model: self.model.clone() });
        }
    }
}

/// A file in work. Dropping it stops the work.
pub struct File {
    job: JobId,
    pub answers: Answers,
    using: Using,
}

impl File {
    pub fn over(&self) -> End {
        self.using.process.over().unwrap_or(End::Crashed)
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let mut book = self.using.process.shared.book();
        if book.routes.remove(&Key::Job(self.job)).is_some() {
            let _ = book.send(&Request::Drop { job: self.job });
        }
    }
}

async fn write(mut stdin: ChildStdin, mut frames: mpsc::UnboundedReceiver<Vec<u8>>) {
    while let Some(frame) = frames.recv().await {
        if stdin.write_all(&frame).await.is_err() || stdin.flush().await.is_err() {
            return;
        }
    }
}

/// Ends when the worker closes its output, or sends what nobody can read.
async fn read(mut stdout: ChildStdout, shared: Arc<Shared>, words: broadcast::Sender<(SessionId, String)>) {
    loop {
        let r = match protocol::read_frame_async(&mut stdout).await {
            Ok(Some(body)) => protocol::decode::<Response>(&body),
            Ok(None) => return,
            Err(e) => Err(e),
        };
        match r {
            Ok(r) => {
                let ok = shared.book().receive(r, &words);
                if !ok {
                    shared.end(End::Fault);
                }
            }
            Err(e) => return log::error!("stt: bad frame from the worker: {e}"),
        }
    }
}

/// Returns when the process is gone.
async fn watch(mut child: Child, mut reader: JoinHandle<()>, shared: &Shared, limits: Limits) {
    let mut tick = tokio::time::interval(limits.tick);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = shared.ended.notified() => break,
            // Its last answers were read before this.
            _ = &mut reader => {
                shared.end(End::Crashed);
                break;
            }
            _ = tick.tick() => {
                let stuck = {
                    let mut book = shared.book();
                    let stuck = book.tick(&limits);
                    let _ = book.send(&Request::Ping);
                    stuck
                };
                if stuck {
                    log::warn!("stt worker {:?} is stuck", child.id());
                    shared.end(End::Hung);
                }
            }
        }
    }
    let how = shared.book().over;
    log::info!("stt worker {:?} ends: {how:?}", child.id());
    if how == Some(End::Asked) && tokio::time::timeout(limits.leave, child.wait()).await.is_ok() {
        return;
    }
    if let Err(e) = child.kill().await {
        log::warn!("stt: killing the worker: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book() -> (Book, mpsc::UnboundedReceiver<Vec<u8>>) {
        let (to_worker, frames) = mpsc::unbounded_channel();
        let book = Book {
            over: None,
            to_worker,
            routes: HashMap::new(),
            models: HashMap::new(),
            main: None,
            users: HashMap::new(),
            holds: None,
            gpu: false,
            pace: 1.0,
            unanswered: Duration::ZERO,
        };
        (book, frames)
    }

    fn file(lane: Lane) -> Wait {
        Wait::File { lane, read: Duration::ZERO, patience: 1.0 }
    }

    /// Seconds until the worker counts as stuck, if it answers pings and nothing else.
    fn seconds(book: &mut Book) -> f32 {
        let limits = Limits::default();
        for i in 1..100_000 {
            book.unanswered = Duration::ZERO;
            if book.tick(&limits) {
                return i as f32 * limits.tick.as_secs_f32();
            }
        }
        f32::INFINITY
    }

    fn wait(book: &mut Book, job: u64, wait: Wait) {
        let _ = book.ask(Key::Job(JobId(job)), wait, &Request::Ping);
    }

    #[test]
    fn a_stuck_take_costs_seconds_by_its_length() {
        for (samples, pace, most) in [(5 * 16_000, 1.0, 15.0), (5 * 16_000, 0.3, 7.5), (60 * 16_000, 0.3, 14.5)] {
            let (mut b, _frames) = book();
            b.pace = pace;
            wait(&mut b, 1, Wait::Take(samples));
            let s = seconds(&mut b);
            assert!(s > 4.0 && s <= most, "{samples} samples at {pace}: {s} s");
        }
    }

    #[test]
    fn a_worker_that_answers_nothing_is_stuck_after_three_seconds() {
        let (mut b, _frames) = book();
        let ticks = (1..100).find(|_| b.tick(&Limits::default())).unwrap();
        assert_eq!(ticks, 12);
    }

    #[test]
    fn a_meeting_that_gives_way_to_a_take_is_not_stuck() {
        let (mut b, _frames) = book();
        wait(&mut b, 1, file(Lane::Batch));
        b.holds = Some((SessionId(1), 0));
        assert_eq!(seconds(&mut b), f32::INFINITY, "for as long as the user talks");
        b.holds = None;
        assert!(seconds(&mut b) < 61.0);
    }

    #[test]
    fn a_slow_computer_gets_the_time_it_needs() {
        let (mut b, _frames) = book();
        let timings = vf_core::SttTimings { audio_ms: 10_000, decode_ms: 15_000, tail_ms: 0 };
        b.learn(&SttResult { text: String::new(), language: None, segments: vec![], timings });
        assert_eq!(b.pace, 4.5);
        wait(&mut b, 1, Wait::Take(10 * 16_000));
        assert!(seconds(&mut b) > 60.0);
    }
}
