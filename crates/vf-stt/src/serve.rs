//! The worker's order of work. One thread decodes; a take that is being recorded goes before every file, and a file
//! gives way between two chunks. The words for the pill come last: they are looked for only while nothing else is to do,
//! and anything but more audio stops that. Whatever could keep that thread busy for long (loading a model, reading a meeting)
//! runs on a thread of its own.
use crate::preview::Pace;
use crate::protocol::{self, JobId, Key, Lane, Request, Response, What};
use crate::worker::{Cuts, Dictation, Engine, Fault, Pages, Replay, Stopper};
use std::collections::{HashMap, VecDeque};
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

/// A decode that may be stopped.
#[derive(Clone, PartialEq)]
enum Running {
    /// Of a meeting. It is decoded again afterwards.
    Chunk(JobId),
    /// For the pill.
    Look,
    /// A second look at a take, or at the recording of one: see [`Dictation::look_again`].
    Again(Key),
}

impl Running {
    /// `req` does not wait for the end of it.
    fn gives_way(&self, req: &Request) -> bool {
        match (self, req) {
            (_, Request::Push { .. }) => false,
            (Running::Look, _) => true,
            (Running::Again(Key::Take(s)), Request::Cancel { s: of }) => s == of,
            // Its own end needs what it finds.
            (Running::Again(Key::Take(s)), Request::Finish { s: of }) => s != of,
            (Running::Again(Key::Job(job)) | Running::Chunk(job), Request::Drop { job: of }) => job == of,
            _ => matches!(req, Request::Finish { .. } | Request::File { lane: Lane::Live, .. }),
        }
    }
}

/// Stops what is being decoded when something comes that must not wait for it.
#[derive(Default)]
struct Brake {
    /// Requests other than audio, sent and not yet handled, oldest first.
    waiting: VecDeque<Request>,
    running: Option<(Running, Stopper)>,
    pulled: bool,
}

impl Brake {
    fn pull(&mut self, req: &Request) {
        if is_audio(req) {
            return;
        }
        self.waiting.push_back(req.clone());
        if let Some((what, stop)) = &self.running
            && what.gives_way(req)
        {
            stop(true);
            self.pulled = true;
        }
    }

    /// False when something is waiting, so the decode should not start. A second look belongs to the decode before it:
    /// only what would stop it keeps it from starting.
    fn arm(&mut self, what: Running, stopper: Option<Stopper>) -> bool {
        let free = match what {
            Running::Again(_) => !self.waiting.iter().any(|req| what.gives_way(req)),
            _ => self.waiting.is_empty(),
        };
        if free {
            self.running = stopper.map(|s| (what, s));
        }
        free
    }

    /// True when the decode was stopped, or may have been.
    fn release(&mut self) -> bool {
        if let Some((_, stop)) = self.running.take() {
            stop(false);
        }
        std::mem::take(&mut self.pulled)
    }
}

fn is_audio(req: &Request) -> bool {
    matches!(req, Request::Push { .. })
}

/// Looks again for the words that `dictation` missed. False when something else goes first: the rest is still to do.
fn look_again(brake: &Mutex<Brake>, of: &Key, dictation: &mut Dictation, engine: &mut dyn Engine) -> bool {
    while dictation.missed() {
        if !lock(brake).arm(Running::Again(of.clone()), engine.stopper()) {
            return false;
        }
        dictation.look_again(engine, || lock(brake).release());
    }
    true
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
    Take(Box<Replay>),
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
            What::Take => Work::Take(Box::new(Replay::new(wav, opts, ear)?)),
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

/// What to do while no request waits.
#[derive(Clone, Copy)]
enum Next {
    File(usize),
    Look,
}

struct Take {
    model: ModelId,
    dictation: Dictation,
    began: Instant,
}

struct Worker {
    make: Maker,
    out: Out,
    brake: Arc<Mutex<Brake>>,
    tx: Sender<Event>,
    models: HashMap<ModelId, Box<dyn Engine>>,
    paces: HashMap<ModelId, Pace>,
    take: Option<Take>,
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
    let (models, paces) = Default::default();
    Worker { make, out, brake, tx, models, paces, take: None, files: Vec::new() }.run(&rx)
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
                lock(brake).pull(&req);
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
                (None, Some(Next::File(at))) => self.step(at),
                (None, Some(Next::Look)) => self.look(),
                (None, None) => true,
            };
            if !ok {
                return 3;
            }
        }
    }

    fn ready(&self) -> Option<Next> {
        let can = |f: &File| f.work.is_some() && (f.lane == Lane::Live || self.take.is_none());
        let files = self.files.iter().enumerate().filter(|(_, f)| can(f));
        if let Some((at, _)) = files.min_by_key(|(_, f)| f.rank()) {
            return Some(Next::File(at));
        }
        self.take.as_ref().filter(|t| t.dictation.wants_preview(t.began.elapsed())).map(|_| Next::Look)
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
                if !is_audio(&req) {
                    lock(&self.brake).waiting.pop_front();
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
                self.paces.remove(&spec.id);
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
            Request::Begin { s, model, opts, words } => {
                if let Some(e) = self.models.get_mut(&model) {
                    e.vad_reset();
                    let mut dictation = Dictation::new(s, opts, Cuts::default());
                    // What can't be stopped would keep the text waiting.
                    if words && e.stopper().is_some() {
                        dictation = dictation.with_preview(&**e, self.paces.get(&model).copied().unwrap_or_default());
                    }
                    self.take = Some(Take { model, dictation, began: Instant::now() });
                } else {
                    log::error!("stt-worker: a take for a model that is not loaded: {}", model.0);
                }
                true
            }
            Request::Push { s, pcm } => {
                let Some(take) = self.take.as_mut().filter(|t| t.dictation.id() == s) else { return true };
                let Some(engine) = self.models.get_mut(&take.model) else { return true };
                if !take.dictation.push(&mut **engine, pcm) {
                    return true;
                }
                if !send(&self.out, &Response::Going) {
                    return false;
                }
                !take.dictation.missed()
                    || !look_again(&self.brake, &Key::Take(s), &mut take.dictation, &mut **engine)
                    || send(&self.out, &Response::Going)
            }
            Request::Hush { s } => {
                if let Some(take) = self.take.as_mut().filter(|t| t.dictation.id() == s) {
                    take.dictation.hush();
                }
                true
            }
            Request::Finish { s } => {
                let received = Instant::now();
                let result = match self.take.take_if(|t| t.dictation.id() == s) {
                    Some(Take { model, mut dictation, .. }) => match self.models.get_mut(&model) {
                        Some(engine) => {
                            dictation.close(&mut **engine);
                            // The decode is done, so the time it had is not the time of what comes now.
                            if dictation.missed() && !send(&self.out, &Response::Going) {
                                return false;
                            }
                            if !look_again(&self.brake, &Key::Take(s), &mut dictation, &mut **engine) {
                                log::info!("stt-worker: a second look at take {} gave way", s.0);
                            }
                            dictation.result(received)
                        }
                        None => Err(Fault::new("no model loaded")),
                    },
                    None => Err(Fault::new(format!("no take {}", s.0))),
                };
                self.answer(Key::Take(s), result)
            }
            Request::Cancel { s } => {
                if let Some(take) = self.take.take_if(|t| t.dictation.id() == s)
                    && let Some(engine) = self.models.get_mut(&take.model)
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

    /// Looks for more words of the take that is being recorded.
    fn look(&mut self) -> bool {
        let Some(take) = &mut self.take else { return true };
        let Some(engine) = self.models.get_mut(&take.model) else { return true };
        if !lock(&self.brake).arm(Running::Look, engine.stopper()) {
            return true;
        }
        let (dictation, began) = (&mut take.dictation, take.began);
        let text = dictation.preview(&mut **engine, || began.elapsed(), || lock(&self.brake).release());
        if let Some(pace) = dictation.pace() {
            self.paces.insert(take.model.clone(), pace);
        }
        text.is_empty() || send(&self.out, &Response::Words { s: dictation.id(), text })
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
                    if !lock(&self.brake).arm(Running::Chunk(job), engine.stopper()) {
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
                // What a take interrupts is still missed, so it comes first the next time.
                let more = if replay.missed() {
                    if !replay.look_again(&mut **engine, |d, e| look_again(&self.brake, &Key::Job(job), d, e)) {
                        return true;
                    }
                    true
                } else {
                    replay.step(&mut **engine)
                };
                if more {
                    let piece = Piece { progress: replay.progress(), ..Default::default() };
                    return send(&self.out, &Response::Piece { job, piece });
                }
                let Some(Work::Take(replay)) = file.work.take() else { return true };
                self.end(at, replay.result())
            }
            None => true,
        }
    }
}
