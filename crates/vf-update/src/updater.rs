use crate::install::{After, Install, check};
use crate::manifest::{Fail, File, Key, MAX_LIST, Manifest, Release, Signed, Verdict, judge};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::watch;
use vf_core::{UpdateState, remove_inside};

const RELEASES: &str = "https://github.com/infiniV/VoiceFlow/releases/tag/v";
const LOOK_AGAIN: Duration = Duration::from_millis(100);
const TELL_EVERY: Duration = Duration::from_millis(250);
/// How often a broken connection is made again before it waits for the next check.
const TRIES: u32 = 4;
const HOUR: u64 = 3600;

pub struct Config {
    /// Where the list is.
    pub url: String,
    pub key: Key,
    /// The version that runs.
    pub current: Version,
    /// A folder of the updater's own.
    pub dir: PathBuf,
    pub install: Install,
    /// Such as `linux-x86_64`.
    pub platform: String,
}

/// The app around the updater.
pub trait Host: Send + Sync {
    /// Is there a dictation, a meeting or a file job? Asked before every step and every piece of a download.
    fn busy(&self) -> bool;
    fn changed(&self, state: &UpdateState);
}

/// What outlives the program. Never sent anywhere.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// 0 to 99, drawn once.
    bucket: Option<u8>,
    /// The newest release this copy was told of, by a list with a good signature.
    seen: Option<Version>,
    last_check: Option<u64>,
    /// Downloaded and checked.
    ready: Option<Signed>,
    /// Newer, and for the user to get.
    offered: Option<Version>,
}

struct Ready {
    version: Version,
    file: File,
    path: PathBuf,
}

pub struct Updater {
    cfg: Config,
    host: Arc<dyn Host>,
    http: vf_net::Client,
    saved: Mutex<Saved>,
    ready: Mutex<Option<Ready>>,
    state: Mutex<UpdateState>,
    last_try: Mutex<Option<Instant>>,
    /// Held by the one check or installation that is under way.
    one: tokio::sync::Mutex<()>,
    stop: watch::Sender<()>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn draw() -> u8 {
    fastrand::u8(0..100)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Updater {
    pub fn new(cfg: Config, host: Arc<dyn Host>) -> Updater {
        let read = std::fs::read(cfg.dir.join(STATE)).ok().and_then(|b| serde_json::from_slice(&b).ok());
        let up = Updater {
            http: vf_net::Client::new(Duration::from_secs(20), Some(Duration::from_secs(60))),
            saved: Mutex::new(read.unwrap_or_default()),
            ready: Mutex::new(None),
            state: Mutex::new(UpdateState::Idle),
            last_try: Mutex::new(None),
            one: Default::default(),
            stop: watch::Sender::new(()),
            cfg,
            host,
        };
        up.pick_up();
        up
    }

    pub fn state(&self) -> UpdateState {
        lock(&self.state).clone()
    }

    pub fn last_check(&self) -> Option<u64> {
        lock(&self.saved).last_check
    }

    /// Is it time to look without being asked? Once a day. Something that waits to be installed is looked after more
    /// often, so that a release that was stopped does not go in.
    pub fn due(&self) -> bool {
        let waits = lock(&self.ready).is_some();
        let every = if waits { 6 * HOUR } else { 24 * HOUR };
        let tried = lock(&self.last_try).is_some_and(|t| t.elapsed().as_secs() < 4 * HOUR);
        // A clock that was put back makes the last check lie in the future.
        !tried && self.last_check().is_none_or(|last| now().checked_sub(last).is_none_or(|ago| ago >= every))
    }

    /// Looks for a release and downloads it. `asked`: by the user, who then gets it whatever the percentage is, unless
    /// it was stopped, and is told what went wrong. Returns when it is done, stopped or failed.
    pub async fn run(&self, asked: bool) {
        let mut stop = self.stop.subscribe();
        let end = tokio::select! {
            biased;
            _ = stop.changed() => Ok(self.resting()),
            end = async {
                let _one = self.one.lock().await;
                self.look(asked).await
            } => end,
        };
        *lock(&self.last_try) = Some(Instant::now());
        self.set(end.unwrap_or_else(|e| {
            log::warn!("no update: {e:?}");
            if asked { UpdateState::Failed { why: e.to_string() } } else { self.resting() }
        }));
    }

    /// Ends the check or download that is under way. What is ready stays.
    pub fn stop(&self) {
        self.stop.send_replace(());
    }

    /// Deletes everything, the number of this copy too. The next check draws another.
    pub async fn forget(&self) {
        self.stop();
        let _one = self.one.lock().await;
        *lock(&self.saved) = Saved::default();
        *lock(&self.ready) = None;
        if let (Some(above), Some(name)) = (self.cfg.dir.parent(), self.cfg.dir.file_name().and_then(|n| n.to_str()))
            && let Err(e) = vf_core::clear_inside(above, name)
        {
            log::warn!("deleting {}: {e}", self.cfg.dir.display());
        }
        // As if it had just looked: the app erases more after this, and a check now would write its file again.
        *lock(&self.last_try) = Some(Instant::now());
        self.set(UpdateState::Idle);
    }

    /// Puts what is ready in place of the program. `restart`: the user asked for the new version now.
    pub fn install(&self, restart: bool) -> Result<After, Fail> {
        let Ok(_one) = self.one.try_lock() else { return Err(Fail::Busy) };
        let mut ready = lock(&self.ready);
        let Some(r) = &*ready else { return Err(Fail::NothingReady) };
        if self.host.busy() {
            return Err(Fail::Busy);
        }
        let done = self.cfg.install.replace(&r.path, &r.file.sha256, restart);
        match &done {
            Ok(_) => log::info!("{} takes the place of {}", r.version, self.cfg.current),
            Err(e) => log::error!("installing {}: {e:?}", r.version),
        }
        // Anything else may go better the next time.
        if matches!(done, Ok(_) | Err(Fail::Damaged)) {
            // A Windows installer still runs from this file. The next start deletes it.
            let _ = remove_inside(&self.cfg.dir, &r.path);
            *ready = None;
            drop(ready);
            self.save(|s| s.ready = None).ok();
            self.set(self.resting());
        }
        done
    }

    fn set(&self, state: UpdateState) {
        let mut now = lock(&self.state);
        if *now != state {
            now.clone_from(&state);
            drop(now);
            self.host.changed(&state);
        }
    }

    /// What there is to say while nothing happens.
    fn resting(&self) -> UpdateState {
        if let Some(r) = &*lock(&self.ready) {
            return UpdateState::Ready { version: r.version.to_string() };
        }
        match &lock(&self.saved).offered {
            Some(v) => UpdateState::Available { version: v.to_string(), link: format!("{RELEASES}{v}") },
            None => UpdateState::Idle,
        }
    }

    fn save(&self, change: impl FnOnce(&mut Saved)) -> Result<(), Fail> {
        let mut saved = lock(&self.saved);
        change(&mut saved);
        std::fs::create_dir_all(&self.cfg.dir)?;
        let tmp = self.cfg.dir.join("state.tmp");
        std::fs::write(&tmp, serde_json::to_vec(&*saved).unwrap_or_default())?;
        Ok(std::fs::rename(&tmp, self.cfg.dir.join(STATE))?)
    }

    /// At start: draws the number, takes up what the last run left ready, and deletes the rest.
    fn pick_up(&self) {
        let saved = lock(&self.saved).clone();
        let newer = |v: &Version| *v > self.cfg.current;
        let ready = saved.ready.as_ref().and_then(|signed| {
            let release = signed.open(&self.cfg.key).ok().filter(|r| newer(&r.version))?;
            let r = self.file_of(&release)?;
            r.path.metadata().is_ok_and(|m| m.len() == r.file.size).then_some(r)
        });
        let offered = saved.offered.filter(|v| newer(v) && self.cfg.install.package().is_none());
        if let Err(e) = self.save(|s| {
            s.bucket = s.bucket.filter(|b| *b < 100).or_else(|| Some(draw()));
            s.offered = offered;
            s.ready = s.ready.take().filter(|_| ready.is_some());
        }) {
            log::warn!("the updater's own file: {e:?}");
        }
        let keep = ready.as_ref().map(|r| r.path.clone());
        self.tidy(|p| keep.as_deref() == Some(p) || p.extension().is_some_and(|e| e == "part"));
        *lock(&self.ready) = ready;
        *lock(&self.state) = self.resting();
    }

    fn tidy(&self, keep: impl Fn(&Path) -> bool) {
        for entry in std::fs::read_dir(&self.cfg.dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if !keep(&path) && path.file_name().is_some_and(|n| n != STATE) {
                let _ = remove_inside(&self.cfg.dir, &path);
            }
        }
    }

    /// The file in `release` for this copy, and where it goes. `None`: there is none for this platform.
    fn file_of(&self, release: &Release) -> Option<Ready> {
        let (package, end) = self.cfg.install.package()?;
        let file = release.files.get(&format!("{}-{package}", self.cfg.platform))?.clone();
        let path = self.cfg.dir.join(format!("voiceflow-{}.{end}", release.version));
        Some(Ready { version: release.version.clone(), file, path })
    }

    async fn wait_idle(&self, meanwhile: impl Fn() -> UpdateState) {
        while self.host.busy() {
            self.set(meanwhile());
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }

    async fn look(&self, asked: bool) -> Result<UpdateState, Fail> {
        self.wait_idle(|| UpdateState::Waiting).await;
        self.set(UpdateState::Checking);
        let list = Manifest::read(&self.list().await?)?;
        let release = list.signed.open(&self.cfg.key)?;
        let version = &release.version;
        let (seen, bucket) = {
            let mut saved = lock(&self.saved);
            (saved.seen.clone(), *saved.bucket.get_or_insert_with(draw))
        };
        let verdict = judge(version, list.percent(), &self.cfg.current, seen.as_ref(), bucket, asked);
        // Without the percentage: the log goes into the problem report, and both together narrow down the bucket.
        log::info!("the newest release is {version}: {verdict:?}");
        if verdict == Verdict::Old {
            return Err(Fail::Old);
        }
        // What was ready or offered before stays only while the list still names it.
        let on = matches!(verdict, Verdict::NotYet | Verdict::Take);
        let stays = |v: &Version| on && v == version;
        let old = lock(&self.ready).take_if(|r| !stays(&r.version));
        let gone = old.is_some();
        self.save(|s| {
            if verdict != Verdict::Nothing {
                s.seen = s.seen.take().max(Some(version.clone()));
            }
            s.last_check = Some(now());
            s.offered = s.offered.take().filter(stays);
            if gone {
                s.ready = None;
            }
        })?;
        if let Some(old) = old {
            let _ = remove_inside(&self.cfg.dir, &old.path);
        }
        let nothing = || if asked { UpdateState::Nothing } else { self.resting() };
        if verdict != Verdict::Take {
            return Ok(nothing());
        }
        if self.cfg.install.package().is_none() {
            self.save(|s| s.offered = Some(version.clone()))?;
        } else if lock(&self.ready).is_none() {
            let Some(r) = self.file_of(&release) else { return Ok(nothing()) };
            self.download(&r).await?;
            self.save(|s| s.ready = Some(list.signed.clone()))?;
            *lock(&self.ready) = Some(r);
        }
        Ok(self.resting())
    }

    async fn list(&self) -> Result<Vec<u8>, Fail> {
        let mut reply =
            self.http.get(&self.cfg.url).timeout(Duration::from_secs(60)).send().await.map_err(Fail::Net)?;
        if reply.status() != 200 {
            return Err(Fail::Status(reply.status()));
        }
        let mut body = Vec::new();
        while let Some(piece) = reply.chunk().await.map_err(Fail::Net)? {
            body.extend_from_slice(&piece);
            if body.len() > MAX_LIST {
                return Err(Fail::Unreadable);
            }
        }
        Ok(body)
    }

    async fn download(&self, r: &Ready) -> Result<(), Fail> {
        let part = self.cfg.dir.join(format!("{}.part", &r.file.sha256[..16]));
        self.tidy(|p| p == part);
        let mut tries = 0;
        loop {
            let had = have(&part);
            self.wait_idle(|| self.progress(r, had, true)).await;
            match self.fetch(r, &part).await {
                Ok(true) => break,
                Ok(false) => {}
                Err(Fail::CutOff) => {
                    tries = if have(&part) > had { 1 } else { tries + 1 };
                    if tries >= TRIES {
                        return Err(Fail::CutOff);
                    }
                    tokio::time::sleep(Duration::from_millis(500) * tries).await;
                }
                Err(e) => {
                    // A part of a file that did not fit would only be in the way.
                    if matches!(e, Fail::NoRoom | Fail::Damaged) {
                        remove_inside(&self.cfg.dir, &part).ok();
                    }
                    return Err(e);
                }
            }
        }
        let (whole, hash) = (part.clone(), r.file.sha256.clone());
        let good = tokio::task::spawn_blocking(move || check(&whole, &hash)).await;
        if let Err(e) = good.unwrap_or(Err(Fail::Damaged)) {
            remove_inside(&self.cfg.dir, &part).ok();
            return Err(e);
        }
        Ok(std::fs::rename(&part, &r.path)?)
    }

    fn progress(&self, r: &Ready, done: u64, paused: bool) -> UpdateState {
        UpdateState::Downloading { version: r.version.to_string(), done, total: r.file.size, paused }
    }

    /// Adds to `part` until all of it is there (`true`) or somebody wants to talk (`false`). Closing the connection is
    /// what stops the server from sending on.
    async fn fetch(&self, r: &Ready, part: &Path) -> Result<bool, Fail> {
        let (mut done, total) = (have(part), r.file.size);
        if done == total {
            return Ok(true);
        }
        let mut ask = self.http.get(&r.file.url);
        if done > 0 {
            ask = ask.header("range", &format!("bytes={done}-"));
        }
        let mut reply = ask.send().await.map_err(cut_off)?;
        match reply.status() {
            206 if done > 0 => {}
            200 => done = 0,
            // The part is larger than the file there.
            416 => return Err(Fail::Damaged),
            other => return Err(Fail::Status(other)),
        }
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(part)?;
        if done == 0 {
            file.set_len(0).ok();
        }
        self.set(self.progress(r, done, false));
        let mut told = Instant::now();
        while done < total {
            let Some(piece) = reply.chunk().await.map_err(cut_off)? else { return Err(Fail::CutOff) };
            done += piece.len() as u64;
            if done > total {
                return Err(Fail::Damaged);
            }
            file.write_all(&piece)?;
            if self.host.busy() {
                return Ok(false);
            }
            if told.elapsed() >= TELL_EVERY {
                told = Instant::now();
                self.set(self.progress(r, done, false));
            }
        }
        file.sync_all()?;
        Ok(true)
    }
}

const STATE: &str = "state.json";

fn have(part: &Path) -> u64 {
    part.metadata().map_or(0, |m| m.len())
}

fn cut_off(e: vf_net::Error) -> Fail {
    match e {
        vf_net::Error::Offline => Fail::Net(e),
        vf_net::Error::Http(_) => Fail::CutOff,
    }
}
