//! The one speech worker of the app: starts it, replaces it when it stops, and finds the processor it can work on.
use crate::process::{Answer, End, File, Limits, NotLoaded, Process, Using};
use crate::protocol::{JobId, Lane, What};
use anyhow::{Context, Result, anyhow, bail};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
use tokio::runtime::Handle;
use tokio::sync::{broadcast, mpsc};
use vf_core::{ComputePref, EngineInfo, FileJob, ModelSpec, Piece, SessionId, SpeechEngine, SttOptions, SttResult};

/// More time for a second try, in case the computer was only slow.
const SECOND_TRY: f32 = 3.0;

/// Runs `exe stt-worker` for takes, meetings and files. A take whose worker stops is lost to it: the caller decodes its
/// file with [`Supervisor::take_file`]. A meeting goes on by itself from its last piece.
pub struct Supervisor {
    exe: PathBuf,
    rt: Handle,
    limits: Limits,
    words: broadcast::Sender<(SessionId, String)>,
    state: Mutex<State>,
    jobs: AtomicU64,
}

#[derive(Debug, Clone, PartialEq)]
struct Model {
    spec: ModelSpec,
    path: PathBuf,
    compute: ComputePref,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum OnCpu {
    #[default]
    No,
    /// For one take: the GPU failed, most often because another program holds its memory.
    Once,
    /// Until another model or processor is chosen: the GPU hung twice, or it crashed before it ever loaded a model.
    Always,
}

#[derive(Default)]
struct State {
    /// The model for dictation.
    main: Option<Model>,
    process: Option<Arc<Process>>,
    cpu: OnCpu,
    gpu_worked: bool,
    gpu_hung: bool,
    /// The process that has the take, until its end.
    holds: Option<(SessionId, Arc<Process>)>,
    restarts: u32,
}

impl State {
    /// Forgets a process that ended, and draws the conclusion from how.
    fn bury(&mut self) {
        let Some((how, gpu)) = self.process.as_ref().and_then(|p| Some((p.over()?, p.on_gpu()))) else { return };
        self.process = None;
        if how == End::Asked {
            return;
        }
        self.restarts += 1;
        log::warn!("stt: {how}{}", if gpu { ", on the GPU" } else { "" });
        if !gpu {
            return;
        }
        let always = match how {
            End::Hung => std::mem::replace(&mut self.gpu_hung, true),
            End::Crashed => !self.gpu_worked,
            End::Fault | End::Asked => false,
        };
        if always {
            log::warn!("stt: the CPU does it until another model or processor is chosen");
            self.cpu = OnCpu::Always;
        } else if self.cpu == OnCpu::No {
            log::warn!("stt: this take runs on the CPU");
            self.cpu = OnCpu::Once;
        }
    }

    fn process(&mut self) -> Option<&Arc<Process>> {
        self.bury();
        self.process.as_ref()
    }

    /// Before new work: leaves the CPU that a failure of the GPU forced on the last take.
    fn try_gpu_again(&mut self) {
        if self.cpu != OnCpu::Once || self.process().is_some_and(|p| p.live()) {
            return;
        }
        self.cpu = OnCpu::No;
        if let Some(p) = &self.process {
            log::info!("stt: trying the GPU again");
            p.end(End::Asked);
        }
    }
}

/// The recording of one take.
#[derive(Debug, Clone)]
pub struct TakeFile {
    pub model: ModelSpec,
    pub model_path: PathBuf,
    /// Counts while no model for dictation is chosen.
    pub compute: ComputePref,
    pub wav: PathBuf,
    pub opts: SttOptions,
    /// `Live` when it goes to the cursor.
    pub lane: Lane,
}

impl Supervisor {
    /// `exe` is normally `std::env::current_exe()`. The worker is looked after on `rt`, whoever calls.
    pub fn new(exe: PathBuf, rt: Handle) -> Supervisor {
        Supervisor::with_limits(exe, rt, Limits::default())
    }

    #[doc(hidden)]
    pub fn with_limits(exe: PathBuf, rt: Handle, limits: Limits) -> Supervisor {
        let (words, state) = (broadcast::channel(64).0, Mutex::default());
        Supervisor { exe, rt, limits, words, state, jobs: AtomicU64::new(1) }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The model for dictation as it is loaded now, with the processor it really runs on.
    pub fn info(&self) -> Option<EngineInfo> {
        let mut st = self.state();
        let main = st.main.as_ref()?.spec.id.clone();
        st.process()?.info(&main)
    }

    pub fn is_running(&self) -> bool {
        self.state().process().is_some()
    }

    pub fn worker_pid(&self) -> Option<u32> {
        self.state().process()?.pid()
    }

    /// How many times a worker stopped that nobody told to.
    pub fn restarts(&self) -> u32 {
        let mut st = self.state();
        st.bury();
        st.restarts
    }

    /// More words of the take that is being recorded, as they are heard. For the pill: they are not the text.
    pub fn words(&self) -> broadcast::Receiver<(SessionId, String)> {
        self.words.subscribe()
    }

    /// Chooses the model for dictation and loads it. Does nothing if it is loaded. Another model or processor replaces
    /// the worker: a take in it fails, a meeting goes on in the new one.
    pub async fn load(&self, spec: &ModelSpec, path: &Path, compute: ComputePref) -> Result<EngineInfo> {
        let model = Model { spec: spec.clone(), path: path.into(), compute };
        {
            let mut st = self.state();
            if st.main.as_ref() != Some(&model) {
                st.main = Some(model);
                if let Some(p) = st.process.take() {
                    p.end(End::Asked);
                }
                (st.cpu, st.gpu_worked, st.gpu_hung) = (OnCpu::No, false, false);
            }
            st.try_gpu_again();
        }
        self.ready().await
    }

    /// Starts the worker and loads the model for dictation, if that is not done.
    pub async fn ready(&self) -> Result<EngineInfo> {
        Ok(self.main().await?.1)
    }

    async fn main(&self) -> Result<(Using, EngineInfo)> {
        let main = self.state().main.clone().context("no model loaded")?;
        self.with(&main).await
    }

    /// The worker, started if there is none, and the processor for a model that wants `compute`.
    fn process(&self, compute: ComputePref) -> Result<(Arc<Process>, ComputePref, bool)> {
        let mut st = self.state();
        let process = match st.process() {
            Some(p) => p.clone(),
            None => {
                let main = st.main.as_ref().map(|m| m.spec.id.clone());
                let p = Process::spawn(&self.exe, &self.rt, self.limits, main, self.words.clone())?;
                let p = Arc::new(p);
                st.process = Some(p.clone());
                p
            }
        };
        let wanted = st.main.as_ref().map_or(compute, |m| m.compute);
        let compute = if st.cpu == OnCpu::No { wanted } else { ComputePref::Cpu };
        Ok((process, compute, !st.gpu_worked))
    }

    /// A worker with `model` loaded. Tries twice.
    async fn with(&self, model: &Model) -> Result<(Using, EngineInfo)> {
        let mut last = anyhow!("the speech worker did not start");
        // Being replaced is no failure, so it does not count.
        let mut tries = 0;
        while tries < 2 {
            let (process, compute, shaders) = self.process(model.compute)?;
            let using = Using::new(process.clone(), model.spec.id.clone());
            let mut loaded = process.load(&model.spec, &model.path, compute, shaders).await;
            let is_main = self.state().main.as_ref().is_some_and(|m| m.spec.id == model.spec.id);
            if let Err(NotLoaded::Failed { message, gpu: true }) = &loaded {
                log::warn!("stt: {} does not load on the GPU: {message}", model.spec.id.0);
                if is_main {
                    process.end(End::Fault);
                } else {
                    // The dictation model stays where it is.
                    loaded = process.load(&model.spec, &model.path, ComputePref::Cpu, false).await;
                }
            }
            match loaded {
                Ok(info) => {
                    self.state().gpu_worked |= info.backend != "cpu";
                    return Ok((using, info));
                }
                Err(NotLoaded::Failed { message, gpu: false }) => bail!(message),
                Err(NotLoaded::Failed { message, gpu: true }) => (last, tries) = (anyhow!(message), tries + 1),
                Err(NotLoaded::Ended(End::Asked)) => {}
                Err(NotLoaded::Ended(end)) => (last, tries) = (anyhow!("{end}"), tries + 1),
            }
        }
        Err(last)
    }

    /// `words`: look for words while the take is recorded, see [`Supervisor::words`].
    pub async fn begin(&self, s: SessionId, opts: SttOptions, words: bool) -> Result<()> {
        self.state().try_gpu_again();
        // An unload may end the process between the two steps.
        for _ in 0..3 {
            let (using, info) = self.main().await?;
            if using.process().begin(s, &info.model, opts.clone(), words).is_ok() {
                self.state().holds = Some((s, using.process().clone()));
                return Ok(());
            }
        }
        bail!("the speech worker keeps stopping")
    }

    fn holder(&self, s: SessionId) -> Result<Arc<Process>> {
        let st = self.state();
        let held = st.holds.as_ref().filter(|(held, _)| *held == s);
        Ok(held.with_context(|| format!("no take {}", s.0))?.1.clone())
    }

    /// Never waits. An error means the worker with this take is gone.
    pub fn push(&self, s: SessionId, pcm16k: Vec<f32>) -> Result<()> {
        self.holder(s)?.push(s, pcm16k)
    }

    /// The key came up: stops looking for words, before the last of the audio is here.
    pub fn hush(&self, s: SessionId) {
        if let Ok(process) = self.holder(s) {
            process.hush(s);
        }
    }

    pub async fn finish(&self, s: SessionId) -> Result<SttResult> {
        let released = Instant::now();
        let process = self.holder(s)?;
        self.state().holds = None;
        let mut answers = process.finish(s)?;
        match answers.recv().await {
            Some(Answer::Final(mut r)) => {
                r.timings.tail_ms = released.elapsed().as_millis() as u64;
                Ok(r)
            }
            Some(Answer::Failed { message, .. }) => bail!(message),
            Some(_) => bail!("unexpected answer to a take"),
            None => bail!("{}", process.over().unwrap_or(End::Crashed)),
        }
    }

    /// The take gets no text. After [`Supervisor::finish`] it stops only what may take long.
    pub fn cancel(&self, s: SessionId) {
        if let Ok(process) = self.holder(s) {
            process.cancel(s);
            self.state().holds = None;
        } else if let Some(process) = self.state().process() {
            process.cancel(s);
        }
    }

    /// Before a take is decoded again: gives up on a decode that is still running, and leaves the GPU for this take. A
    /// newer take that is being recorded is left alone.
    pub fn give_up(&self) {
        let mut st = self.state();
        let Some(p) = st.process().cloned() else { return };
        if p.holds() {
            return;
        }
        if p.live() {
            p.end(End::Hung);
            st.bury();
        } else if p.on_gpu() {
            p.end(End::Asked);
            if st.cpu == OnCpu::No {
                st.cpu = OnCpu::Once;
            }
        }
    }

    fn job(&self) -> JobId {
        JobId(self.jobs.fetch_add(1, Ordering::Relaxed))
    }

    /// Decodes the recording of a take, the way it is decoded while it is recorded.
    pub async fn take_file(&self, f: TakeFile) -> Result<SttResult> {
        let model = Model { spec: f.model, path: f.model_path, compute: f.compute };
        // Someone waits for a live one, and the take machine gives it no time for more.
        let tries = if f.lane == Lane::Live { 1 } else { 2 };
        let mut last = End::Asked;
        let mut tried = 0;
        while tried < tries {
            let (using, _) = self.with(&model).await?;
            let file = using.file(self.job(), f.wav.clone(), What::Take, f.lane, f.opts.clone(), SECOND_TRY);
            last = match file {
                Ok(mut file) => match last_answer(&mut file, |_| {}).await? {
                    Ok(r) => return Ok(r),
                    Err(end) => end,
                },
                Err(end) => end,
            };
            tried += u32::from(last != End::Asked);
        }
        bail!("{last}")
    }

    /// Ends an idle worker to give its memory back, and waits until it is gone. The choice of model stays, and the next
    /// use loads it. Beside a meeting only the model for dictation goes, if the meeting does not use it.
    pub async fn unload(&self) {
        let Some(p) = self.state().process().cloned() else { return };
        if !p.unload() {
            return;
        }
        if p.over().is_some() {
            p.gone().await;
            log::info!("stt worker {:?} unloaded", p.pid());
        } else {
            log::info!("stt: the model for dictation is unloaded beside a job");
        }
    }
}

/// Reads answers to the last one. `Err(End)`: the process ended first.
async fn last_answer(file: &mut File, mut piece: impl FnMut(Piece)) -> Result<Result<SttResult, End>> {
    loop {
        match file.answers.recv().await {
            Some(Answer::Piece(p)) => piece(p),
            Some(Answer::Final(r)) => return Ok(Ok(r)),
            Some(Answer::Failed { message, .. }) => bail!(message),
            Some(Answer::Loaded(_)) => bail!("unexpected answer to a file"),
            None => return Ok(Err(file.over())),
        }
    }
}

#[async_trait::async_trait]
impl SpeechEngine for Supervisor {
    async fn transcribe_file(&self, job: FileJob, pieces: mpsc::UnboundedSender<Piece>) -> Result<SttResult> {
        let model = Model { spec: job.model, path: job.model_path, compute: job.compute };
        let (mut upto, mut stops) = (job.from, 0);
        let mut segments = Vec::new();
        self.state().try_gpu_again();
        loop {
            let (using, _) = self.with(&model).await?;
            let what = What::Meeting { ch: job.ch, from: upto };
            let patience = if stops == 0 { 1.0 } else { SECOND_TRY };
            let end = match using.file(self.job(), job.wav.clone(), what, Lane::Batch, job.opts.clone(), patience) {
                Ok(mut file) => {
                    let got = last_answer(&mut file, |p| {
                        if p.upto > upto {
                            (upto, stops) = (p.upto, 0);
                        }
                        segments.extend(p.segments.iter().cloned());
                        let _ = pieces.send(p);
                    });
                    match got.await? {
                        Ok(mut r) => {
                            let text: Vec<&str> = segments.iter().map(|t| t.text.as_str()).collect();
                            (r.text, r.segments) = (text.join(" "), segments);
                            return Ok(r);
                        }
                        Err(end) => end,
                    }
                }
                Err(end) => end,
            };
            // A worker that we replaced is not a failure.
            if end != End::Asked {
                stops += 1;
            }
            if stops == 2 {
                bail!("{end}, twice at the same place");
            }
        }
    }
}
