//! The microphone for dictation: which device, and when it is open.
//!
//! It stays open, with half a second kept, until [`crate::first_word`] has proof that closing loses nobody's first word.
//! From then on it opens at the key press and closes a minute after the last take.

use crate::first_word::{MARGIN_MS, Proof, Proofs, SLOWEST_OPEN_MS, Voice};
use crate::{DeviceWatch, Link, MicSource, list_mics, watch_devices};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use vf_core::{CaptureSource, DeviceInfo, DeviceKey, PcmChunk, Result};

/// How long a proven microphone stays open after a take: people often go on talking.
const LINGER: Duration = Duration::from_secs(60);
const RETRY_AFTER: Duration = Duration::from_secs(10);

/// Where microphones come from. Tests and the headless app have their own.
pub trait Devices: Send + Sync + 'static {
    /// Every microphone; the one the system picked has `is_default`.
    fn list(&self) -> Result<Vec<(DeviceInfo, Link)>>;
    /// `None`: whatever the system uses, when the list does not say.
    fn open(&self, device: Option<&DeviceInfo>) -> Result<MicSource>;
}

/// The devices of this computer.
pub struct System;

impl Devices for System {
    fn list(&self) -> Result<Vec<(DeviceInfo, Link)>> {
        list_mics()
    }
    fn open(&self, device: Option<&DeviceInfo>) -> Result<MicSource> {
        match device {
            Some(d) => MicSource::open_exact(d.clone()),
            None => MicSource::open(None),
        }
    }
}

/// A headset's microphone the system had picked, and the one used instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub headset: String,
    pub using: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Target {
    device: Option<DeviceInfo>,
    skipped: Option<Skipped>,
}

/// The user's choice while it is connected, else the system's. A headset that only the system chose is passed over: its
/// microphone would turn the music it plays into a phone call.
fn pick(list: &[(DeviceInfo, Link)], chosen: Option<&DeviceKey>) -> Target {
    if let Some((device, _)) = chosen.and_then(|key| list.iter().find(|(d, _)| d.key == *key)) {
        return Target { device: Some(device.clone()), skipped: None };
    }
    let Some((system, link)) = list.iter().find(|(d, _)| d.is_default) else { return Target::default() };
    let with = |want: Link| list.iter().find(|(_, l)| *l == want).map(|(d, _)| d);
    match with(Link::BuiltIn).or(with(Link::Usb)).filter(|_| *link == Link::Bluetooth) {
        Some(other) => Target {
            device: Some(other.clone()),
            skipped: Some(Skipped { headset: system.name.clone(), using: other.name.clone() }),
        },
        None => Target { device: Some(system.clone()), skipped: None },
    }
}

/// An error for the log. Devices often carry their owner's name.
fn nameless(e: &anyhow::Error, target: &Target) -> String {
    let why = format!("{e:#}");
    match &target.device {
        Some(d) if !d.name.is_empty() => why.replace(&d.name, "the microphone"),
        _ => why,
    }
}

struct Open {
    mic: MicSource,
    asked: Instant,
    since: Instant,
    /// Its opening time is in the proof.
    timed: bool,
}

impl Open {
    fn is_dead(&self, now: Instant) -> bool {
        self.mic.is_dead(self.since, now)
    }
}

enum Slot {
    Closed,
    Opening,
    Open(Box<Open>),
}

/// Whoever gets the audio now.
struct User {
    id: u64,
    /// Until the microphone is open.
    waiting: Option<mpsc::Sender<PcmChunk>>,
    /// The microphone test, which moves along to another device. A take keeps the device it started with.
    test: Option<mpsc::Sender<PcmChunk>>,
    pressed: Instant,
    /// No audio was coming in when the key went down.
    cold: bool,
    /// Where in the take's audio the key went down.
    press_at_ms: u64,
}

struct State {
    chosen: Option<DeviceKey>,
    /// `None` until the devices were listed once.
    target: Option<Target>,
    slot: Slot,
    /// Counts openings, so that a late one is thrown away.
    round: u64,
    user: Option<User>,
    next_user: u64,
    pressed: Option<(Instant, bool)>,
    idle_since: Instant,
    failed: Option<(Instant, String)>,
    /// Another device is due once the take is over.
    moving: bool,
    proofs: Proofs,
}

/// A take's hold on the microphone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capture {
    pub id: u64,
    /// Real audio is already coming in.
    pub live: bool,
}

/// What a take can say about its device. `None` from [`Mics::stop`] means nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Judged {
    device: DeviceKey,
    /// The microphone was closed when the key went down.
    pub cold: bool,
    /// Too slow for a first word, whatever was said.
    pub too_slow: bool,
    /// A voice before this point of the take's audio is a clipped first word.
    pub until_ms: u64,
}

struct Inner {
    devices: Box<dyn Devices>,
    save: Box<dyn Fn(&Proofs) + Send + Sync>,
    /// The time. Tests have their own.
    clock: Box<dyn Fn() -> Instant + Send + Sync>,
    state: Mutex<State>,
}

pub struct Mics {
    inner: Arc<Inner>,
    watch: Mutex<Option<DeviceWatch>>,
}

impl Mics {
    /// `save` gets the proofs whenever they change. No device is touched before [`Mics::choose`] or a key press.
    pub fn new(devices: impl Devices, proofs: Proofs, save: impl Fn(&Proofs) + Send + Sync + 'static) -> Mics {
        Mics::with_clock(devices, proofs, save, Instant::now)
    }

    fn with_clock(
        devices: impl Devices,
        proofs: Proofs,
        save: impl Fn(&Proofs) + Send + Sync + 'static,
        clock: impl Fn() -> Instant + Send + Sync + 'static,
    ) -> Mics {
        let state = State {
            chosen: None,
            target: None,
            slot: Slot::Closed,
            round: 0,
            user: None,
            next_user: 1,
            pressed: None,
            idle_since: clock(),
            failed: None,
            moving: false,
            proofs,
        };
        let inner = Inner {
            devices: Box::new(devices),
            save: Box::new(save),
            clock: Box::new(clock),
            state: Mutex::new(state),
        };
        Mics { inner: Arc::new(inner), watch: Mutex::new(None) }
    }

    /// Follows the devices of this computer as they come and go.
    pub fn follow(&self) {
        let inner = Arc::downgrade(&self.inner);
        let changed = move |_: Vec<DeviceInfo>| {
            if let Some(inner) = inner.upgrade() {
                inner.retarget();
            }
        };
        match watch_devices(Box::new(changed)) {
            Ok(w) => *self.watch.lock().unwrap_or_else(PoisonError::into_inner) = Some(w),
            Err(e) => log::warn!("not following microphones as they come and go: {e:#}"),
        }
    }

    /// The microphone the user picked, `None` for the system's. Lists the devices, so not on a thread that is in a hurry.
    pub fn choose(&self, key: Option<DeviceKey>) {
        self.inner.lock().chosen = key;
        self.inner.retarget();
    }

    /// The devices may have changed.
    pub fn refresh(&self) {
        self.inner.retarget();
    }

    /// The key went down. Call it before anything else a take needs: a closed microphone starts to open here.
    pub fn press(&self, at: Instant) {
        let mut st = self.inner.lock();
        let timed = st.time_opening();
        let now = (self.inner.clock)();
        let live = matches!(&st.slot, Slot::Open(o) if !o.is_dead(now) && o.mic.is_live(now));
        st.pressed = Some((at, !live));
        self.inner.ensure_open(&mut st, at);
        self.inner.save(st, timed);
    }

    /// Sends the audio of a take to `tx`, the kept half second first. While the microphone is still opening the audio
    /// follows as it comes. If it cannot open, `tx` is dropped and [`Mics::error`] says why.
    pub fn start(&self, tx: mpsc::Sender<PcmChunk>) -> Capture {
        let mut st = self.inner.lock();
        self.inner.connect(&mut st, tx, false)
    }

    /// The same for the microphone test. `None` while a take has the microphone.
    pub fn start_test(&self, tx: mpsc::Sender<PcmChunk>) -> Option<u64> {
        let mut st = self.inner.lock();
        if st.user.as_ref().is_some_and(|u| u.test.is_none()) {
            return None;
        }
        Some(self.inner.connect(&mut st, tx, true).id)
    }

    /// How long the start sound has to wait. A sound that plays in the stretch where a first word is looked for would be
    /// taken for one. Zero when nothing is looked for.
    pub fn quiet_for(&self, id: u64) -> Duration {
        let st = self.inner.lock();
        let Some(user) = st.user.as_ref().filter(|u| u.id == id) else { return Duration::ZERO };
        if user.cold {
            return Duration::from_millis(MARGIN_MS);
        }
        let proof = st.proof();
        match proof.slowest().filter(|ms| *ms <= SLOWEST_OPEN_MS && !proof.may_close()) {
            Some(ms) => Duration::from_millis(ms + MARGIN_MS)
                .saturating_sub((self.inner.clock)().saturating_duration_since(user.pressed)),
            None => Duration::ZERO,
        }
    }

    /// The take or test is over. Does nothing when somebody else has the microphone by now.
    pub fn stop(&self, id: u64) -> Option<Judged> {
        let mut st = self.inner.lock();
        let user = st.user.take_if(|u| u.id == id)?;
        let timed = st.time_opening();
        st.idle_since = (self.inner.clock)();
        let judged = st.judge(&user);
        if let Slot::Open(o) = &mut st.slot {
            o.mic.stop().ok();
        }
        if std::mem::take(&mut st.moving) {
            self.inner.settle(&mut st);
        }
        self.inner.save(st, timed);
        judged.filter(|_| user.test.is_none())
    }

    /// The microphone stopped sending audio during take `id`.
    pub fn lost(&self, id: u64) {
        let mut st = self.inner.lock();
        if st.user.as_ref().is_some_and(|u| u.id == id) {
            // The take stays its user until it is stopped.
            discard(std::mem::replace(&mut st.slot, Slot::Closed));
        }
    }

    /// Counts a take. `spoke`: words came out of it, so it had a first word. `early`: `Voice::before(until_ms)`.
    pub fn judge(&self, take: &Judged, spoke: bool, early: bool) {
        // Without words only an opening that was too slow says something: the words may be what it lost.
        if !spoke && !(take.cold && take.too_slow) {
            return;
        }
        let clipped = take.too_slow || early;
        let mut st = self.inner.lock();
        let proof = st.proofs.entry(&take.device);
        let could_close = proof.may_close();
        proof.take(clipped);
        let (clean, slowest) = (proof.clean, proof.slowest());
        if could_close && clipped {
            log::warn!(
                "a first word was clipped: this microphone stays open from now on (slowest opening {slowest:?} ms)"
            );
        } else if clipped {
            log::info!("closing this microphone would have clipped a first word (slowest opening {slowest:?} ms)");
        } else {
            log::info!("first word safe for {clean} takes in a row (slowest opening {slowest:?} ms)");
        }
        self.inner.save(st, true);
    }

    /// Call it now and then while no take runs: closes a proven microphone, and opens again one that is not or that died.
    pub fn tick(&self, now: Instant) {
        let mut st = self.inner.lock();
        let timed = st.time_opening();
        if st.user.is_none() && st.target.is_some() {
            let may_close = st.proof().may_close();
            let idle = now.saturating_duration_since(st.idle_since) >= LINGER;
            let failed = st.failed.as_ref().is_some_and(|(t, _)| now.saturating_duration_since(*t) < RETRY_AFTER);
            match &st.slot {
                Slot::Open(o) if may_close && (idle || o.is_dead(now)) => {
                    log::info!("mic closed");
                    discard(std::mem::replace(&mut st.slot, Slot::Closed));
                }
                Slot::Open(o) if o.is_dead(now) => self.inner.ensure_open(&mut st, now),
                Slot::Closed if !may_close && !failed => self.inner.ensure_open(&mut st, now),
                _ => {}
            }
        }
        self.inner.save(st, timed);
    }

    pub fn is_open(&self) -> bool {
        matches!(self.inner.lock().slot, Slot::Open(_))
    }

    /// The device in use, or the one that would be.
    pub fn name(&self) -> Option<String> {
        let st = self.inner.lock();
        match &st.slot {
            Slot::Open(o) => Some(o.mic.info().name.clone()),
            _ => st.target.as_ref()?.device.as_ref().map(|d| d.name.clone()),
        }
    }

    pub fn error(&self) -> Option<String> {
        self.inner.lock().failed.as_ref().map(|(_, e)| e.clone())
    }

    /// The headset that was skipped, until [`Mics::told`].
    pub fn untold(&self) -> Option<Skipped> {
        let st = self.inner.lock();
        st.target.as_ref().and_then(|t| t.skipped.clone()).filter(|_| !st.proofs.headset_told)
    }

    /// Forgets what was learned about every microphone. The user is erasing it, so this is not saved.
    pub fn forget(&self) {
        self.inner.lock().proofs = Proofs::default();
    }

    /// The user has seen the notice. It is never shown again.
    pub fn told(&self) {
        let mut st = self.inner.lock();
        st.proofs.headset_told = true;
        self.inner.save(st, true);
    }

    pub fn proofs(&self) -> Proofs {
        self.inner.lock().proofs.clone()
    }
}

impl State {
    /// The device that is open, or the one that would be opened.
    fn key(&self) -> Option<DeviceKey> {
        match &self.slot {
            Slot::Open(o) => Some(o.mic.info().key.clone()),
            _ => self.target.as_ref()?.device.as_ref().map(|d| d.key.clone()),
        }
    }

    fn proof(&self) -> Proof {
        self.key().map(|k| self.proofs.of(&k)).unwrap_or_default()
    }

    /// Notes how long the open microphone took, once its first sound is in. True when that is news.
    fn time_opening(&mut self) -> bool {
        let Slot::Open(o) = &mut self.slot else { return false };
        let Some(sound) = o.mic.first_sound().filter(|_| !o.timed) else { return false };
        o.timed = true;
        let (key, ms) = (o.mic.info().key.clone(), ms_between(o.asked, sound));
        log::info!("mic sent its first sound after {ms} ms");
        self.proofs.entry(&key).opened(ms);
        true
    }

    fn judge(&self, user: &User) -> Option<Judged> {
        let device = self.key()?;
        if user.cold {
            let sound = if let Slot::Open(o) = &self.slot { o.mic.first_sound() } else { None };
            let too_slow = sound.is_none_or(|t| ms_between(user.pressed, t) > SLOWEST_OPEN_MS);
            return Some(Judged { device, cold: true, too_slow, until_ms: MARGIN_MS });
        }
        // An open microphone that may be closed was only lingering. It lost nothing and proves nothing.
        let proof = self.proofs.of(&device);
        let slowest = proof.slowest().filter(|_| !proof.may_close())?;
        let until_ms = user.press_at_ms + slowest + MARGIN_MS;
        Some(Judged { device, cold: false, too_slow: slowest > SLOWEST_OPEN_MS, until_ms })
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Saves without the lock: the store may be busy.
    fn save(&self, st: MutexGuard<'_, State>, changed: bool) {
        let proofs = changed.then(|| st.proofs.clone());
        drop(st);
        if let Some(p) = proofs {
            (self.save)(&p);
        }
    }

    fn connect(self: &Arc<Self>, st: &mut State, tx: mpsc::Sender<PcmChunk>, test: bool) -> Capture {
        let now = (self.clock)();
        let (pressed, cold) = st.pressed.take().unwrap_or((now, false));
        self.ensure_open(st, now);
        let id = st.next_user;
        st.next_user += 1;
        let mut user = User { id, test: test.then(|| tx.clone()), waiting: None, pressed, cold, press_at_ms: 0 };
        let mut live = false;
        match &mut st.slot {
            Slot::Open(o) => {
                live = o.mic.is_live(now);
                user.press_at_ms = o.mic.ring_ms().saturating_sub(ms_between(pressed, now));
                o.mic.start(tx).ok();
            }
            _ => user.waiting = Some(tx),
        }
        st.user = Some(user);
        Capture { id, live }
    }

    /// Opens the microphone unless it is open, or about to be.
    fn ensure_open(self: &Arc<Self>, st: &mut State, asked: Instant) {
        if !self.usable(st) {
            self.open(st, asked);
        }
    }

    fn usable(&self, st: &State) -> bool {
        match &st.slot {
            Slot::Open(o) => !o.is_dead((self.clock)()),
            Slot::Opening => true,
            Slot::Closed => false,
        }
    }

    fn open(self: &Arc<Self>, st: &mut State, asked: Instant) {
        st.round += 1;
        let (round, me) = (st.round, self.clone());
        let old = std::mem::replace(&mut st.slot, Slot::Opening);
        let (known, chosen) = (st.target.clone(), st.chosen.clone());
        std::thread::spawn(move || {
            drop(old);
            let (target, opened) = me.find_and_open(known, chosen.as_ref());
            me.opened(round, asked, target, opened);
        });
    }

    /// The known device first, which saves listing them all; a fresh look when it is gone.
    fn find_and_open(&self, known: Option<Target>, chosen: Option<&DeviceKey>) -> (Target, Result<MicSource>) {
        if let Some(t) = known.filter(|t| t.device.is_some()) {
            match self.devices.open(t.device.as_ref()) {
                Ok(mic) => return (t, Ok(mic)),
                Err(e) => log::warn!("opening the microphone: {}; looking for another", nameless(&e, &t)),
            }
        }
        let target = pick(&self.devices.list().unwrap_or_default(), chosen);
        let opened = self.devices.open(target.device.as_ref());
        (target, opened)
    }

    fn opened(self: &Arc<Self>, round: u64, asked: Instant, target: Target, opened: Result<MicSource>) {
        let now = (self.clock)();
        let mut st = self.lock();
        if st.round != round {
            drop(st);
            return drop(opened);
        }
        let named = st.target.insert(target).clone();
        match opened {
            Ok(mut mic) => {
                if let Some(user) = &mut st.user
                    && let Some(tx) = user.waiting.take().or(user.test.clone())
                {
                    mic.start(tx).ok();
                }
                st.failed = None;
                st.slot = Slot::Open(Box::new(Open { mic, asked, since: now, timed: false }));
            }
            Err(e) => {
                let why = format!("{e:#}");
                // A computer without a microphone is asked again and again.
                if st.failed.take().is_none_or(|(_, before)| before != why) {
                    log::error!("no microphone: {}", nameless(&e, &named));
                }
                st.failed = Some((now, why));
                st.slot = Slot::Closed;
                // Whoever waits for its first audio hears at once that none will come. A test that had some goes on with
                // the next microphone.
                if let Some(user) = &mut st.user
                    && user.waiting.take().is_some()
                    && user.test.is_some()
                {
                    st.user = None;
                }
            }
        }
    }

    /// Looks at the devices again and moves to the right one.
    fn retarget(self: &Arc<Self>) {
        let list = self.devices.list();
        let mut st = self.lock();
        let list = match list {
            Ok(list) => list,
            Err(e) => {
                log::warn!("listing the microphones: {e:#}");
                // What is open stays. Without any idea of a device the system's own choice has to do.
                if st.target.is_some() {
                    return;
                }
                Vec::new()
            }
        };
        let target = pick(&list, st.chosen.as_ref());
        if st.target.as_ref() == Some(&target) && self.usable(&st) {
            return;
        }
        if target.skipped.is_some() {
            log::info!("the system's microphone is a headset's; using another one");
        }
        let same_device = st.target.as_ref().is_some_and(|t| t.device == target.device);
        st.target = Some(target);
        st.failed = None;
        if st.user.as_ref().is_some_and(|u| u.test.is_none()) {
            st.moving |= !same_device;
        } else {
            self.settle(&mut st);
        }
    }

    /// Opens the target, or leaves it closed when that is proven to be safe.
    fn settle(self: &Arc<Self>, st: &mut State) {
        let target = st.target.as_ref().and_then(|t| t.device.as_ref()).map(|d| d.key.clone());
        let may_close = target.is_some_and(|k| st.proofs.of(&k).may_close());
        if may_close && st.user.is_none() {
            // A microphone that is still opening is thrown away when it comes.
            st.round += 1;
            discard(std::mem::replace(&mut st.slot, Slot::Closed));
        } else {
            self.open(st, (self.clock)());
        }
    }
}

fn ms_between(from: Instant, to: Instant) -> u64 {
    to.saturating_duration_since(from).as_millis() as u64
}

/// Closing a stream waits for the sound server, so it gets its own thread.
fn discard(slot: Slot) {
    if let Slot::Open(o) = slot {
        std::thread::spawn(move || drop(o));
    }
}

impl Judged {
    /// The `early` of [`Mics::judge`].
    pub fn early(&self, voice: &Voice) -> bool {
        voice.before(self.until_ms)
    }
}

#[cfg(test)]
mod tests;
