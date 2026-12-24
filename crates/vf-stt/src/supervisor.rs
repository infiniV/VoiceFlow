use crate::protocol::{self, Request, Response};
use anyhow::{Context, anyhow, bail};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{Mutex, broadcast, mpsc};
use vf_core::{Channel, ComputePref, EngineInfo, ModelSpec, Result, SessionId, SpeechEngine, SttOptions, SttResult};

const LOAD_TIMEOUT: Duration = Duration::from_secs(180);
const FINISH_TIMEOUT: Duration = Duration::from_secs(120);
const UNLOAD_GRACE: Duration = Duration::from_secs(1);

/// Spawns `exe stt-worker` and restarts it on crash. A GPU fault costs one take on the CPU; the next tries the GPU.
pub struct Supervisor {
    exe: PathBuf,
    partials: broadcast::Sender<(SessionId, String)>,
    state: Mutex<State>,
    info: std::sync::Mutex<Option<EngineInfo>>,
}

struct Worker {
    child: Child,
    stdin: ChildStdin,
    replies: mpsc::UnboundedReceiver<Response>,
    /// The take this process was given. A worker that replaced another one starts without it.
    holds: Option<SessionId>,
}

#[derive(Default)]
struct State {
    worker: Option<Worker>,
    model: Option<(ModelSpec, PathBuf, ComputePref)>,
    /// Until the next `load`: the GPU hung, or it crashed before it ever loaded this model.
    cpu_only: bool,
    /// For one take: the GPU failed, most often because another program holds its memory.
    cpu_once: bool,
    backend_gpu: bool,
    /// The GPU has loaded this model before, so a crash is worth another try.
    gpu_worked: bool,
    session: Option<(SessionId, SttOptions, Vec<f32>)>,
    spawns: u32,
    loads: u32,
    /// Set by `unload`; the next `ensure` respawn is a reload, not a crash restart.
    unloaded: bool,
}

enum Failure {
    /// The worker died or faulted on the GPU; a retry on a fresh worker may succeed.
    Retry(anyhow::Error),
    Fatal(anyhow::Error),
}

impl Supervisor {
    /// `exe` is normally `std::env::current_exe()`.
    pub fn new(exe: PathBuf) -> Supervisor {
        Supervisor {
            exe,
            partials: broadcast::channel(64).0,
            state: Mutex::new(State::default()),
            info: std::sync::Mutex::new(None),
        }
    }

    pub fn info(&self) -> Option<EngineInfo> {
        self.info.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub async fn worker_pid(&self) -> Option<u32> {
        let st = self.state.lock().await;
        st.worker.as_ref().and_then(|w| w.child.id())
    }

    /// How many times a worker has been respawned after dying or faulting.
    pub async fn restarts(&self) -> u32 {
        let st = self.state.lock().await;
        st.spawns.saturating_sub(st.loads)
    }

    fn set_info(&self, info: Option<EngineInfo>) {
        *self.info.lock().unwrap_or_else(|e| e.into_inner()) = info;
    }

    fn spawn(&self) -> Result<Worker> {
        let mut child = Command::new(&self.exe)
            .arg("stt-worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("spawn {} stt-worker", self.exe.display()))?;
        let stdin = child.stdin.take().context("worker stdin")?;
        let mut stdout = child.stdout.take().context("worker stdout")?;
        let (tx, replies) = mpsc::unbounded_channel();
        let partials = self.partials.clone();
        tokio::spawn(async move {
            while let Ok(Some(body)) = protocol::read_frame_async(&mut stdout).await {
                match protocol::decode::<Response>(&body) {
                    Ok(Response::Partial { s, text }) => {
                        let _ = partials.send((s, text));
                    }
                    Ok(r) => {
                        if tx.send(r).is_err() {
                            return;
                        }
                    }
                    Err(e) => {
                        log::error!("stt supervisor: bad frame from worker: {e}");
                        return;
                    }
                }
            }
        });
        Ok(Worker { child, stdin, replies, holds: None })
    }

    async fn ensure(&self, st: &mut State) -> std::result::Result<(), Failure> {
        if let Some(w) = st.worker.as_mut()
            && w.child.try_wait().ok().flatten().is_none()
        {
            return Ok(());
        }
        if st.worker.take().is_some() && st.backend_gpu {
            log::warn!("stt worker died on the GPU; this take runs on the CPU");
            st.cpu_once = true;
        }
        st.worker = Some(self.spawn().map_err(Failure::Fatal)?);
        st.spawns += 1;
        if std::mem::take(&mut st.unloaded) {
            st.loads += 1;
        }
        let Some((spec, path, compute)) = st.model.clone() else { return Ok(()) };
        let compute = if st.cpu_only || st.cpu_once { ComputePref::Cpu } else { compute };
        let info = self.call(st, &Request::Load { spec, path, compute }, LOAD_TIMEOUT, None).await?;
        let Response::Loaded(info) = info else { return Err(Failure::Fatal(anyhow!("unexpected reply to Load"))) };
        st.backend_gpu = info.backend != "cpu";
        st.gpu_worked |= st.backend_gpu;
        self.set_info(Some(info));
        Ok(())
    }

    /// Before a new take: leaves the CPU that a GPU fault forced on the last one.
    async fn retry_gpu(&self, st: &mut State) {
        if std::mem::take(&mut st.cpu_once) && st.worker.is_some() {
            log::info!("stt: trying the GPU again");
            self.kill(st).await;
            st.loads += 1;
        }
    }

    /// `ensure`, falling back to the CPU when the GPU fails to load the model.
    async fn ensure_or_cpu(&self, st: &mut State) -> std::result::Result<(), Failure> {
        match self.ensure(st).await {
            Err(Failure::Retry(e)) => {
                log::warn!("stt worker did not start ({e}); trying once more");
                self.ensure(st).await
            }
            r => r,
        }
    }

    async fn send(st: &mut State, req: &Request) -> std::result::Result<(), Failure> {
        let w = st.worker.as_mut().ok_or_else(|| Failure::Retry(anyhow!("no worker")))?;
        let frame = protocol::encode(req).map_err(|e| Failure::Fatal(e.into()))?;
        let r = async {
            w.stdin.write_all(&frame).await?;
            w.stdin.flush().await
        }
        .await;
        r.map_err(|e| Failure::Retry(anyhow!("worker pipe: {e}")))
    }

    async fn call(
        &self,
        st: &mut State,
        req: &Request,
        timeout: Duration,
        progress: Option<&mpsc::Sender<f32>>,
    ) -> std::result::Result<Response, Failure> {
        if let Some(w) = st.worker.as_mut() {
            while w.replies.try_recv().is_ok() {}
        }
        Self::send(st, req).await?;
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            let w = st.worker.as_mut().ok_or_else(|| Failure::Retry(anyhow!("no worker")))?;
            let reply = tokio::time::timeout_at(deadline, w.replies.recv()).await;
            match reply {
                Ok(Some(Response::Progress(p))) => {
                    if let Some(tx) = progress {
                        let _ = tx.try_send(p);
                    }
                }
                Ok(Some(Response::Error { message, gpu_fault })) => {
                    if gpu_fault {
                        log::warn!("stt worker GPU fault: {message}; this take runs on the CPU");
                        st.cpu_once = true;
                        st.backend_gpu = false;
                        self.kill(st).await;
                        return Err(Failure::Retry(anyhow!(message)));
                    }
                    return Err(Failure::Fatal(anyhow!(message)));
                }
                Ok(Some(r)) => return Ok(r),
                Ok(None) => {
                    let _ = w.child.wait().await;
                    if matches!(req, Request::Load { compute, .. } if *compute != ComputePref::Cpu) {
                        log::warn!("stt worker died while loading the model on the GPU");
                        if st.gpu_worked {
                            st.cpu_once = true;
                        } else {
                            st.cpu_only = true;
                        }
                    }
                    return Err(Failure::Retry(anyhow!("stt worker exited")));
                }
                Err(_) => {
                    if st.backend_gpu {
                        st.cpu_only = true;
                    }
                    self.kill(st).await;
                    return Err(Failure::Retry(anyhow!("stt worker timed out")));
                }
            }
        }
    }

    /// Stops the worker to return its memory: asks it to shut down, kills it after 1 s. The model choice is
    /// kept, so the next `begin`, `transcribe_file` or `load` respawns and reloads it. Waits for any call in
    /// flight, since calls hold the state lock.
    pub async fn unload(&self) {
        let mut st = self.state.lock().await;
        self.set_info(None);
        let Some(mut w) = st.worker.take() else { return };
        // A held session survives: `finish` replays it onto a fresh worker.
        st.unloaded = st.model.is_some();
        let pid = w.child.id();
        if let Ok(frame) = protocol::encode(&Request::Shutdown) {
            let _ = w.stdin.write_all(&frame).await;
            let _ = w.stdin.flush().await;
        }
        drop(w.stdin);
        match tokio::time::timeout(UNLOAD_GRACE, w.child.wait()).await {
            Ok(_) => log::info!("stt worker {pid:?} unloaded"),
            Err(_) => {
                log::warn!("stt worker {pid:?} did not exit within {UNLOAD_GRACE:?}; killing it");
                let _ = w.child.kill().await;
            }
        }
    }

    async fn kill(&self, st: &mut State) {
        if let Some(mut w) = st.worker.take() {
            let _ = w.child.kill().await;
        }
    }

    async fn replay_and_finish(&self, st: &mut State, s: SessionId) -> std::result::Result<SttResult, Failure> {
        self.ensure(st).await?;
        let Some((sid, opts, pcm)) = st.session.clone() else {
            return Err(Failure::Fatal(anyhow!("no session {}", s.0)));
        };
        if sid != s {
            return Err(Failure::Fatal(anyhow!("no session {}", s.0)));
        }
        Self::begin_on(st, s, opts).await?;
        for chunk in pcm.chunks(16_000 * 10) {
            Self::send(st, &Request::Push { s, pcm: chunk.to_vec() }).await?;
        }
        self.finish_reply(st, s).await
    }

    async fn begin_on(st: &mut State, s: SessionId, opts: SttOptions) -> std::result::Result<(), Failure> {
        Self::send(st, &Request::Begin { s, opts }).await?;
        if let Some(w) = st.worker.as_mut() {
            w.holds = Some(s);
        }
        Ok(())
    }

    async fn finish_reply(&self, st: &mut State, s: SessionId) -> std::result::Result<SttResult, Failure> {
        match self.call(st, &Request::Finish { s }, FINISH_TIMEOUT, None).await? {
            Response::Final(r) => Ok(r),
            _ => Err(Failure::Fatal(anyhow!("unexpected reply to Finish"))),
        }
    }
}

fn into_err(f: Failure) -> anyhow::Error {
    match f {
        Failure::Retry(e) | Failure::Fatal(e) => e,
    }
}

#[async_trait::async_trait]
impl SpeechEngine for Supervisor {
    async fn load(&self, spec: &ModelSpec, path: &Path, compute: ComputePref) -> Result<EngineInfo> {
        let mut st = self.state.lock().await;
        st.model = Some((spec.clone(), path.to_path_buf(), compute));
        (st.cpu_only, st.cpu_once) = (compute == ComputePref::Cpu, false);
        (st.backend_gpu, st.gpu_worked) = (false, false);
        self.set_info(None);
        self.kill(&mut st).await;
        st.loads += 1;
        if let Err(f) = self.ensure_or_cpu(&mut st).await {
            self.kill(&mut st).await;
            return Err(into_err(f));
        }
        self.info().context("worker loaded no model")
    }

    async fn begin(&self, s: SessionId, opts: SttOptions) -> Result<()> {
        let mut st = self.state.lock().await;
        if st.model.is_none() {
            bail!("no model loaded");
        }
        st.session = Some((s, opts.clone(), Vec::new()));
        self.retry_gpu(&mut st).await;
        if self.ensure_or_cpu(&mut st).await.is_ok() && Self::begin_on(&mut st, s, opts).await.is_err() {
            self.kill(&mut st).await;
        }
        Ok(())
    }

    async fn push(&self, s: SessionId, pcm16k: Vec<f32>) -> Result<()> {
        let mut st = self.state.lock().await;
        match st.session.as_mut() {
            Some((sid, _, buf)) if *sid == s => buf.extend_from_slice(&pcm16k),
            _ => bail!("no session {}", s.0),
        }
        let held = st.worker.as_ref().is_some_and(|w| w.holds == Some(s));
        if held && Self::send(&mut st, &Request::Push { s, pcm: pcm16k }).await.is_err() {
            self.kill(&mut st).await;
        }
        Ok(())
    }

    async fn finish(&self, s: SessionId) -> Result<SttResult> {
        let released = Instant::now();
        let mut st = self.state.lock().await;
        let first = if st.worker.as_ref().is_some_and(|w| w.holds == Some(s)) {
            self.finish_reply(&mut st, s).await
        } else {
            Err(Failure::Retry(anyhow!("the stt worker does not hold this take")))
        };
        let r = match first {
            Err(Failure::Retry(e)) => {
                log::warn!("stt finish failed ({e}); replaying the session on a fresh worker");
                self.replay_and_finish(&mut st, s).await
            }
            other => other,
        };
        st.session = None;
        let mut r = r.map_err(into_err)?;
        r.timings.tail_ms = released.elapsed().as_millis() as u64;
        Ok(r)
    }

    async fn cancel(&self, s: SessionId) {
        let mut st = self.state.lock().await;
        if st.session.as_ref().is_some_and(|(sid, _, _)| *sid == s) {
            st.session = None;
        }
        if st.worker.is_some() && Self::send(&mut st, &Request::Cancel { s }).await.is_err() {
            self.kill(&mut st).await;
        }
    }

    async fn transcribe_file(
        &self,
        wav: &Path,
        ch: Channel,
        opts: SttOptions,
        progress: mpsc::Sender<f32>,
    ) -> Result<SttResult> {
        let mut st = self.state.lock().await;
        if st.model.is_none() {
            bail!("no model loaded");
        }
        if st.session.is_none() {
            self.retry_gpu(&mut st).await;
        }
        let req = Request::File { wav: wav.to_path_buf(), ch, opts };
        let mut last = None;
        for _ in 0..2 {
            let r = match self.ensure(&mut st).await {
                Ok(()) => self.call(&mut st, &req, Duration::from_secs(24 * 3600), Some(&progress)).await,
                Err(f) => Err(f),
            };
            match r {
                Ok(Response::Final(r)) => return Ok(r),
                Ok(_) => bail!("unexpected reply to File"),
                Err(Failure::Retry(e)) => last = Some(e),
                Err(Failure::Fatal(e)) => return Err(e),
            }
        }
        Err(last.unwrap_or_else(|| anyhow!("transcription failed")))
    }

    fn partials(&self) -> broadcast::Receiver<(SessionId, String)> {
        self.partials.subscribe()
    }
}
