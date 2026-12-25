//! File names from the project the user talks about: "settings fields dot ts" becomes `settingsFields.ts`.
//!
//! [`window`] finds the project from the terminal the text goes to, [`list`] reads its file names, and [`names`] puts
//! them into the text. File contents and window contents are never read, and no name or path is ever logged.
//!
//! A dictation never waits for any of this. The names are read while the user talks; what is not ready when the text
//! is, is not used.

pub mod list;
pub mod names;
mod said;
pub mod window;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::{Duration, Instant};

pub use names::Names;

/// How many projects stay in memory.
const KEPT: usize = 3;
/// A project that went over the budget is left alone this long.
const REST: Duration = Duration::from_secs(600);
/// How long the lookup at the end of a take waits for the one that started with it.
const PATIENCE: Duration = Duration::from_secs(2);

struct Project {
    root: PathBuf,
    /// `None`: too big or too slow, and when that was found out.
    names: Result<Arc<Names>, Instant>,
}

#[derive(Default)]
struct Inner {
    /// Newest first.
    known: Mutex<Vec<Project>>,
    /// Held while a project is read. A disk that hangs keeps it, and then no project is read again.
    reading: Mutex<()>,
}

/// The projects seen lately. Clones share them.
#[derive(Clone, Default)]
pub struct Projects(Arc<Inner>);

/// The names of one take's project, when they are there.
#[derive(Clone, Default)]
pub struct Found(Arc<OnceLock<Arc<Names>>>);

impl Found {
    /// Never waits.
    pub fn now(&self) -> Option<Arc<Names>> {
        self.0.get().cloned()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Projects {
    /// The user starts to talk: reads the names behind `terminal`, a window's process, so they are fresh when the text
    /// is ready. Returns at once.
    pub fn warm(&self, terminal: Option<u32>) {
        let Some(pid) = terminal else { return };
        let inner = self.0.clone();
        background(move || {
            // Another take is reading; its result is as new as ours would be.
            let Ok(_reading) = inner.reading.try_lock() else { return };
            if let Some(root) = window::project(pid) {
                inner.read(root);
            }
        });
    }

    /// The user has finished: the names of the project the text goes to. Returns at once; [`Found`] fills in later.
    pub fn find(&self, terminal: Option<u32>) -> Found {
        let found = Found::default();
        let Some(pid) = terminal else { return found };
        let (inner, slot) = (self.0.clone(), found.clone());
        background(move || {
            let Some(_reading) = wait_for(&inner.reading) else { return };
            let Some(root) = window::project(pid) else { return };
            // Read when the take began, or by an earlier take if this one was very short.
            let known = lock(&inner.known).iter().find(|p| p.root == root).map(|p| p.names.clone().ok());
            if let Some(names) = known.unwrap_or_else(|| inner.read(root)) {
                let _ = slot.0.set(names);
            }
        });
        found
    }
}

impl Inner {
    /// Reads the names under `root`. The index is built again only when they changed.
    fn read(&self, root: PathBuf) -> Option<Arc<Names>> {
        let before = lock(&self.known).iter().find(|p| p.root == root).map(|p| p.names.clone());
        if let Some(Err(since)) = before
            && since.elapsed() < REST
        {
            return None;
        }
        let t = Instant::now();
        let names = match (list::files(&root, list::TIME), before) {
            (Ok(files), Some(Ok(old))) if old.is_from(&files) => Ok(old),
            (Ok(files), _) => Ok(Arc::new(Names::new(files))),
            (Err(why), _) => {
                log::info!("file names: this project is skipped: {why}");
                Err(Instant::now())
            }
        };
        log::debug!("file names: read {} in {} ms", names.as_ref().map_or(0, |n| n.len()), t.elapsed().as_millis());
        let mut known = lock(&self.known);
        known.retain(|p| p.root != root);
        known.insert(0, Project { root, names: names.clone() });
        known.truncate(KEPT);
        names.ok()
    }
}

fn wait_for(m: &Mutex<()>) -> Option<MutexGuard<'_, ()>> {
    let start = Instant::now();
    loop {
        match m.try_lock() {
            Ok(g) => return Some(g),
            Err(TryLockError::Poisoned(e)) => return Some(e.into_inner()),
            Err(TryLockError::WouldBlock) if start.elapsed() >= PATIENCE => return None,
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

fn background(job: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name("vf-names".into()).spawn(job) {
        log::warn!("file names: no thread: {e}");
    }
}
