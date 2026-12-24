//! The worker's order of work. One thread decodes; a take that is being recorded goes before every file, and a file
//! gives way between two chunks. Whatever could keep that thread busy for long (loading a model, reading a meeting)
//! runs on a thread of its own.
use crate::protocol::{self, JobId, Key, Lane, Request, Response, What};
use crate::worker::{Cuts, Dictation, Engine, Fault, Pages, Replay, Stopper};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
use vf_core::{EngineInfo, ModelId, Piece, SttOptions, SttResult};

/// Makes an engine without a model.
pub type Maker = Arc<dyn Fn() -> Box<dyn Engine> + Send + Sync>;

/// As much as the main thread has: a graph is built on it.
const LOADER_STACK: usize = 8 * 1024 * 1024;

fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Stops the meeting chunk that is being decoded when a take ends meanwhile. The chunk is decoded again afterwards.
#[derive(Default)]
struct Brake {
    /// Requests that must not wait, sent and not yet handled.
    waiting: u32,
    running: Option<Stopper>,
    pulled: bool,
}

impl Brake {
    fn pull(&mut self) {
        self.waiting += 1;
        if let Some(stop) = &self.running {
            stop(true);
            self.pulled = true;
        }
    }

    /// False when something is waiting, so the chunk should not start.
    fn arm(&mut self, stopper: Option<Stopper>) -> bool {
        if self.waiting == 0 {
            self.running = stopper;
        }
        self.waiting == 0
    }

    /// True when the chunk was stopped, or may have been.
    fn release(&mut self) -> bool {
        if let Some(stop) = self.running.take() {
            stop(false);
        }
        std::mem::take(&mut self.pulled)
    }
}

fn cannot_wait(req: &Request) -> bool {
    matches!(req, Request::Finish { .. } | Request::File { lane: Lane::Live, .. })
}

enum Event {
    Request(Request),
    Loaded {
        model: ModelId,
        result: Result<(Box<dyn Engine>, EngineInfo), Fault>,
    },
    Read {
        job: JobId,
        result: Result<Work, Fault>,
    },
    /// The app is gone, or talks nonsense.
    End(i32),
}

enum Work {
    Pages(Pages),
    Take(Replay),
}

impl Work {
    fn read(
        wav: &Path,
        what: What,
        opts: SttOptions,
        max: usize,
        mut ear: Option<Box<dyn Engine>>,
    ) -> Result<Work, Fault> {
        Ok(match what {
            What::Take => Work::Take(Replay::new(wav, opts, ear)?),
            What::Meeting { ch, from } => Work::Pages(Pages::new(wav, ch, from, max, ear.as_mut())?),
        })
    }

    fn piece(&self) -> Piece {
        match self {
            Work::Pages(p) => p.piece(Vec::new()),
            Work::Take(r) => Piece { progress: r.progress(), ..Default::default() },
        }
    }
}

struct File {
    job: JobId,
    model: ModelId,
    lane: Lane,
    what: What,
    opts: SttOptions,
    /// `None` while it is read.
    work: Option<Work>,
}

impl File {
    fn rank(&self) -> (bool, bool) {
        (self.lane != Lane::Live, self.what != What::Take)
    }
}

type Out = Arc<Mutex<dyn Write + Send>>;

fn send(out: &Out, r: &Response) -> bool {
    protocol::write_frame(&mut *lock(out), r).is_ok()
}

struct Worker {
    make: Maker,
    out: Out,
    brake: Arc<Mutex<Brake>>,
    tx: Sender<Event>,
    models: HashMap<ModelId, Box<dyn Engine>>,
    take: Option<(ModelId, Dictation)>,
    files: Vec<File>,
}

/// Serves the protocol until `Shutdown` or the end of the input. Returns the process exit code. `gone` runs on the
/// reading thread when the input ends, for a decode that never comes back.
pub fn serve(
    make: Maker,
    input: impl Read + Send + 'static,
    output: impl Write + Send + 'static,
    gone: impl FnOnce() + Send + 'static,
) -> i32 {
    let out: Out = Arc::new(Mutex::new(output));
    let brake = Arc::new(Mutex::new(Brake::default()));
    let (tx, rx) = channel();
    {
        let (tx, out, brake) = (tx.clone(), out.clone(), brake.clone());
        std::thread::spawn(move || {
            read(input, &tx, &out, &brake);
            gone();
        });
    }
    Worker { make, out, brake, tx, models: HashMap::new(), take: None, files: Vec::new() }.run(&rx)
}

fn read(mut input: impl Read, tx: &Sender<Event>, out: &Out, brake: &Mutex<Brake>) {
    let code = loop {
        let req = match protocol::read_frame(&mut input) {
            Ok(Some(body)) => protocol::decode::<Request>(&body),
            Ok(None) => break 0,
            Err(e) => Err(e),
        };
        match req {
            Ok(Request::Ping) => {
                if !send(out, &Response::Pong) {
                    break 3;
                }
            }
            Ok(req) => {
                if cannot_wait(&req) {
                    lock(brake).pull();
                }
                if tx.send(Event::Request(req)).is_err() {
                    return;
                }
            }
            Err(e) => {
                log::error!("stt-worker: bad frame: {e}");
                break 2;
            }
        }
    };
    let _ = tx.send(Event::End(code));
}

impl Worker {
    fn run(mut self, rx: &Receiver<Event>) -> i32 {
        loop {
            let ready = self.ready();
            let event = match ready {
                Some(_) => match rx.try_recv() {
                    Ok(e) => Some(e),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => return 0,
                },
                None => match rx.recv() {
                    Ok(e) => Some(e),
                    Err(_) => return 0,
                },
            };
            let ok = match (event, ready) {
                (Some(Event::End(code)), _) => return code,
                (Some(Event::Request(Request::Shutdown)), _) => return 0,
                (Some(e), _) => self.handle(e),
                (None, Some(at)) => self.step(at),
                (None, None) => true,
            };
            if !ok {
                return 3;
            }
        }
    }

    /// The file to go on with now.
    fn ready(&self) -> Option<usize> {
        let can = |f: &File| f.work.is_some() && (f.lane == Lane::Live || self.take.is_none());
        let files = self.files.iter().enumerate().filter(|(_, f)| can(f));
        files.min_by_key(|(_, f)| f.rank()).map(|(i, _)| i)
    }

    fn answer(&self, of: Key, result: Result<SttResult, Fault>) -> bool {
        send(
            &self.out,
            &match result {
                Ok(result) => Response::Final { of, result },
                Err(f) => Response::Failed { of, message: f.message, gpu_fault: f.gpu },
            },
        )
    }

    /// False when the app can't be told any more.
    fn handle(&mut self, event: Event) -> bool {
        match event {
            Event::Request(req) => {
                if cannot_wait(&req) {
                    lock(&self.brake).waiting -= 1;
                }
                self.request(req)
            }
            Event::Loaded { model, result } => match result {
                Ok((engine, info)) => {
                    self.models.insert(model, engine);
                    send(&self.out, &Response::Loaded(info))
                }
                Err(f) => self.answer(Key::Model(model), Err(f)),
            },
            Event::Read { job, result } => {
                let Some(at) = self.files.iter().position(|f| f.job == job) else { return true };
                match result {
                    Ok(work) => {
                        let piece = work.piece();
                        self.files[at].work = Some(work);
                        send(&self.out, &Response::Piece { job, piece })
                    }
                    Err(f) => self.end(at, Err(f)),
                }
            }
            Event::End(_) => true,
        }
    }

    fn end(&mut self, at: usize, result: Result<SttResult, Fault>) -> bool {
        let file = self.files.remove(at);
        self.answer(Key::Job(file.job), result)
    }

    fn request(&mut self, req: Request) -> bool {
        match req {
            Request::Load { spec, path, compute } => {
                self.models.remove(&spec.id);
                let (make, tx) = (self.make.clone(), self.tx.clone());
                let load = move || {
                    let mut engine = make();
                    let result = engine.load(&spec, &path, compute).map(|info| (engine, info));
                    let _ = tx.send(Event::Loaded { model: spec.id, result });
                };
                if let Err(e) = std::thread::Builder::new().stack_size(LOADER_STACK).spawn(load) {
                    log::error!("stt-worker: no thread to load a model on: {e}");
                    return false;
                }
                true
            }
            Request::Free { model } => {
                self.models.remove(&model);
                true
            }
            Request::Begin { s, model, opts } => {
                if let Some(e) = self.models.get_mut(&model) {
                    e.vad_reset();
                    self.take = Some((model, Dictation::new(s, opts, Cuts::default())));
                } else {
                    log::error!("stt-worker: a take for a model that is not loaded: {}", model.0);
                }
                true
            }
            Request::Push { s, pcm } => {
                let Some((model, take)) = self.take.as_mut().filter(|(_, t)| t.id() == s) else { return true };
                let Some(engine) = self.models.get_mut(model) else { return true };
                if !take.push(&mut **engine, pcm) {
                    return true;
                }
                send(&self.out, &Response::Partial { s, text: take.text() })
            }
            Request::Finish { s } => {
                let received = Instant::now();
                let result = match self.take.take_if(|(_, t)| t.id() == s) {
                    Some((model, take)) => match self.models.get_mut(&model) {
                        Some(engine) => take.finish(&mut **engine, received),
                        None => Err(Fault::new("no model loaded")),
                    },
                    None => Err(Fault::new(format!("no take {}", s.0))),
                };
                self.answer(Key::Take(s), result)
            }
            Request::Cancel { s } => {
                if let Some((model, _)) = self.take.take_if(|(_, t)| t.id() == s)
                    && let Some(engine) = self.models.get_mut(&model)
                {
                    engine.vad_reset();
                }
                true
            }
            Request::File { job, model, wav, what, lane, opts } => {
                let ear = match self.models.get(&model) {
                    Some(engine) => engine.listener().map(|ear| (ear, engine.max_samples())),
                    None => Err(Fault::new("no model loaded")),
                };
                let (ear, max) = match ear {
                    Ok(e) => e,
                    Err(f) => return self.answer(Key::Job(job), Err(f)),
                };
                let (tx, read) = (self.tx.clone(), opts.clone());
                std::thread::spawn(move || {
                    let result = Work::read(&wav, what, read, max, ear);
                    let _ = tx.send(Event::Read { job, result });
                });
                self.files.push(File { job, model, lane, what, opts, work: None });
                true
            }
            Request::Drop { job } => {
                self.files.retain(|f| f.job != job);
                true
            }
            // `read` answers the first and `run` the second.
            Request::Ping | Request::Shutdown => true,
        }
    }

    /// Decodes one chunk of a file.
    fn step(&mut self, at: usize) -> bool {
        let file = &mut self.files[at];
        let job = file.job;
        let Some(engine) = self.models.get_mut(&file.model) else {
            return self.end(at, Err(Fault::new("no model loaded")));
        };
        match &mut file.work {
            Some(Work::Pages(pages)) => {
                if !pages.is_done() {
                    if !lock(&self.brake).arm(engine.stopper()) {
                        return true;
                    }
                    let result = pages.step(&mut **engine, &file.opts, || lock(&self.brake).release());
                    return match result {
                        Ok(Some(piece)) => send(&self.out, &Response::Piece { job, piece }),
                        Ok(None) => true,
                        Err(f) => self.end(at, Err(f)),
                    };
                }
                let result = pages.result();
                self.end(at, Ok(result))
            }
            Some(Work::Take(replay)) => {
                if replay.step(&mut **engine) {
                    let piece = Piece { progress: replay.progress(), ..Default::default() };
                    return send(&self.out, &Response::Piece { job, piece });
                }
                let Some(Work::Take(replay)) = file.work.take() else { return true };
                let result = replay.finish(&mut **engine);
                self.end(at, result)
            }
            None => true,
        }
    }
}
