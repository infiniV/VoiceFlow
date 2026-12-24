use super::*;
use crate::Feed;
use crate::first_word::CLEAN_TAKES;
use vf_core::{DeviceKind, SAMPLE_RATE};

const ROOM: f32 = 0.002;
const VOICE: f32 = 0.1;

#[derive(Clone)]
struct Clock(Arc<Mutex<Instant>>);

impl Clock {
    fn now(&self) -> Instant {
        *self.0.lock().unwrap()
    }
    fn advance(&self, ms: u64) {
        *self.0.lock().unwrap() += Duration::from_millis(ms);
    }
}

type List = Vec<(DeviceInfo, Link)>;

/// Devices that open at once and send what the test pushes.
#[derive(Clone, Default)]
struct Fake {
    list: Arc<Mutex<List>>,
    opened: Arc<Mutex<Vec<(String, Feed)>>>,
}

impl Devices for Fake {
    fn list(&self) -> Result<List> {
        Ok(self.list.lock().unwrap().clone())
    }
    fn open(&self, device: Option<&DeviceInfo>) -> Result<MicSource> {
        let list = self.list.lock().unwrap();
        let known = device.filter(|d| list.iter().any(|(l, _)| l.key == d.key));
        let info = known.cloned().ok_or_else(|| anyhow::anyhow!("no such microphone"))?;
        let name = info.name.clone();
        let (mic, feed) = MicSource::fed(info, SAMPLE_RATE, 1)?;
        self.opened.lock().unwrap().push((name, feed));
        Ok(mic)
    }
}

fn device(name: &str, link: Link, is_default: bool) -> (DeviceInfo, Link) {
    (DeviceInfo { key: DeviceKey(name.into()), name: name.into(), kind: DeviceKind::Mic, is_default }, link)
}

/// What a test waits for on another thread comes within this, or it fails.
const PATIENCE: Duration = Duration::from_secs(5);

/// The samples until the channel closes.
fn until_closed(rx: &mut mpsc::Receiver<PcmChunk>) -> usize {
    let (start, mut samples) = (Instant::now(), 0);
    loop {
        match rx.try_recv() {
            Ok(c) => samples += c.samples.len(),
            Err(mpsc::error::TryRecvError::Disconnected) => return samples,
            Err(mpsc::error::TryRecvError::Empty) => {
                assert!(start.elapsed() < PATIENCE, "the channel never closed");
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }
}

struct Rig {
    mics: Mics,
    fake: Fake,
    clock: Clock,
    saved: Arc<Mutex<Proofs>>,
    seed: Mutex<u32>,
    /// How long a closed microphone takes to its first sample.
    delay: u64,
}

/// One take as the user sees it, and what it said about the device.
struct Took {
    /// The microphone was open when the key went down.
    warm: bool,
    judged: Option<Judged>,
    early: bool,
    samples: usize,
}

impl Rig {
    fn new(list: List, proofs: Proofs, delay: u64) -> Rig {
        let (fake, clock) = (Fake::default(), Clock(Arc::new(Mutex::new(Instant::now()))));
        *fake.list.lock().unwrap() = list;
        let saved = Arc::new(Mutex::new(proofs.clone()));
        let (save, time) = (saved.clone(), clock.clone());
        let save = move |p: &Proofs| *save.lock().unwrap() = p.clone();
        let mics = Mics::with_clock(fake.clone(), proofs, save, move || time.now());
        Rig { mics, fake, clock, saved, seed: Mutex::new(7), delay }
    }

    /// The app starts with the user's choice. An open microphone has sent a second of the room.
    fn start(self, chosen: Option<&str>) -> Rig {
        self.mics.choose(chosen.map(|k| DeviceKey(k.into())));
        self.settled();
        if self.mics.is_open() {
            self.clock.advance(self.delay);
            self.hear(1_000, ROOM);
        }
        self
    }

    /// Opening runs on its own thread, outside the test's clock.
    fn settled(&self) {
        let start = Instant::now();
        while matches!(self.mics.inner.lock().slot, Slot::Opening) {
            assert!(start.elapsed() < PATIENCE, "never opened");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// The open microphone hears noise for a while.
    fn hear(&self, ms: u64, level: f32) {
        let feed = self.fake.opened.lock().unwrap().last().unwrap().1.clone();
        let mut seed = self.seed.lock().unwrap();
        for _ in 0..ms / 10 {
            let pcm: Vec<f32> = (0..SAMPLE_RATE / 100)
                .map(|_| {
                    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (*seed as f32 / u32::MAX as f32 * 2.0 - 1.0) * level
                })
                .collect();
            self.clock.advance(10);
            feed.push(&pcm, self.clock.now());
        }
    }

    /// A take of one word of 400 ms that starts `speak_at` ms after the key press.
    fn take(&self, speak_at: u64) -> Took {
        let warm = self.mics.is_open();
        self.mics.press(self.clock.now());
        let (tx, mut rx) = mpsc::channel(4_096);
        let capture = self.mics.start(tx);
        self.settled();
        assert_eq!(capture.live, warm, "an opening microphone must not claim to listen");
        // What a closed microphone misses.
        let mut missed = if warm { 0 } else { self.delay };
        self.clock.advance(missed);
        for (ms, level) in [(speak_at, ROOM), (400, VOICE), (600, ROOM)] {
            let gone = missed.min(ms);
            missed -= gone;
            self.hear(ms - gone, level);
        }
        let judged = self.mics.stop(capture.id);
        let (mut voice, mut samples) = (Voice::default(), 0);
        while let Ok(c) = rx.try_recv() {
            samples += c.samples.len();
            voice.feed(&c.samples);
        }
        let early = judged.as_ref().is_some_and(|j| j.early(&voice));
        if let Some(j) = &judged {
            self.mics.judge(j, true, early);
        }
        Took { warm, judged, early, samples }
    }

    /// Nobody talks for this long. The app ticks every 30 s.
    fn rest(&self, secs: u64) {
        for _ in 0..secs / 30 {
            for _ in 0..30 {
                if self.mics.is_open() {
                    self.hear(1_000, ROOM);
                } else {
                    self.clock.advance(1_000);
                }
            }
            self.mics.tick(self.clock.now());
            self.settled();
        }
    }

    fn clean(&self) -> u32 {
        self.saved.lock().unwrap().of(&DeviceKey("Built-in".into())).clean
    }

    fn names(&self) -> Vec<String> {
        self.fake.opened.lock().unwrap().iter().map(|(n, _)| n.clone()).collect()
    }
}

fn built_in() -> List {
    vec![device("Built-in", Link::BuiltIn, true)]
}

fn headset() -> List {
    vec![
        device("Headset", Link::Bluetooth, true),
        device("Webcam", Link::Usb, false),
        device("Built-in", Link::BuiltIn, false),
    ]
}

fn proven(clean: u32) -> Proofs {
    let mut p = Proofs::default();
    *p.entry(&DeviceKey("Built-in".into())) = Proof { clean, opened_in: vec![90] };
    p
}

#[test]
fn an_unproven_microphone_stays_open_and_clips_nothing() {
    let rig = Rig::new(built_in(), Proofs::default(), 90).start(None);
    for speak_at in [0, 20, 300] {
        let t = rig.take(speak_at);
        assert!(t.warm);
        // The half second before the key, and all of the take.
        assert_eq!(t.samples, (500 + speak_at as usize + 1_000) * 16, "{speak_at}");
        rig.rest(300);
        assert!(rig.mics.is_open());
    }
    assert_eq!(rig.clean(), 1, "only the last speaker waited for the opening");
}

#[test]
fn it_closes_after_fifty_clean_takes_and_opens_with_the_key() {
    let rig = Rig::new(built_in(), Proofs::default(), 90).start(None);
    for n in 1..=CLEAN_TAKES {
        assert!(rig.mics.is_open(), "closed after {} takes", n - 1);
        assert!(!rig.take(300).early, "take {n}");
        assert_eq!(rig.clean(), n);
        rig.rest(if n % 10 == 0 { 120 } else { 0 });
    }
    assert!(!rig.mics.is_open());
    let t = rig.take(300);
    let judged = t.judged.unwrap();
    assert!(!t.warm && judged.cold && !judged.too_slow && !t.early);
    assert_eq!(t.samples, (300 - 90 + 1_000) * 16, "everything from the first sample on");
    // It lingers for the next sentence, which says nothing about closing.
    rig.rest(30);
    let next = rig.take(0);
    assert!(next.warm && next.judged.is_none());
    assert_eq!(rig.clean(), CLEAN_TAKES + 1);
    rig.rest(90);
    assert!(!rig.mics.is_open());
}

#[test]
fn one_clipped_word_puts_it_back_to_always_open() {
    let rig = Rig::new(built_in(), proven(CLEAN_TAKES), 90).start(None);
    assert!(!rig.mics.is_open() && rig.names().is_empty(), "nothing to open when it is proven");
    let t = rig.take(40);
    assert!(t.early, "the word was going on when the first sample came");
    assert_eq!(rig.clean(), 0);
    rig.rest(600);
    assert!(rig.mics.is_open());
    assert!(rig.take(0).warm);
}

#[test]
fn an_opening_that_could_hide_a_whole_word_is_a_clip() {
    let rig = Rig::new(built_in(), proven(CLEAN_TAKES), 700).start(None);
    let t = rig.take(100);
    assert_eq!(t.samples, 400 * 16, "nothing is left of the word");
    assert!(t.judged.unwrap().too_slow);
    assert_eq!(rig.clean(), 0);
}

#[test]
fn a_slow_device_never_closes() {
    let rig = Rig::new(built_in(), Proofs::default(), SLOWEST_OPEN_MS + 50).start(None);
    for _ in 0..3 {
        rig.take(2_000);
    }
    assert_eq!(rig.clean(), 0);
}

#[test]
fn a_take_without_words_counts_for_nothing_unless_the_opening_lost_them() {
    let rig = Rig::new(built_in(), proven(7), 90).start(None);
    let device = DeviceKey("Built-in".into());
    let warm = Judged { device: device.clone(), cold: false, too_slow: false, until_ms: 600 };
    rig.mics.judge(&warm, false, false);
    rig.mics.judge(&warm, false, true);
    assert_eq!(rig.clean(), 7);
    rig.mics.judge(&Judged { cold: true, too_slow: true, ..warm }, false, false);
    assert_eq!(rig.clean(), 0);
}

#[test]
fn a_restart_keeps_the_count() {
    let rig = Rig::new(built_in(), proven(CLEAN_TAKES - 1), 90).start(None);
    assert!(rig.mics.is_open());
    rig.take(300);
    // What the app stores is text.
    let stored = serde_json::to_string(&*rig.saved.lock().unwrap()).unwrap();
    let again = Rig::new(built_in(), serde_json::from_str(&stored).unwrap(), 90).start(None);
    assert_eq!(again.clean(), CLEAN_TAKES);
    assert!(!again.mics.is_open(), "proven, so the next start leaves it closed");
    let other = serde_json::from_str::<Proofs>("{\"devices\":{\"x\":{\"clean\":3,\"later\":1}}}").unwrap();
    assert_eq!(other.of(&DeviceKey("x".into())).clean, 3, "a field from another version does no harm");
}

#[test]
fn devices_are_counted_apart() {
    let mut list = built_in();
    list.push(device("Webcam", Link::Usb, false));
    let rig = Rig::new(list, proven(CLEAN_TAKES), 90).start(None);
    assert!(!rig.mics.is_open());
    rig.mics.choose(Some(DeviceKey("Webcam".into())));
    rig.settled();
    assert!(rig.mics.is_open(), "nothing is known about the webcam");
    assert_eq!(rig.names(), ["Webcam"]);
}

#[test]
fn a_headset_the_system_picked_is_skipped_with_one_notice() {
    let rig = Rig::new(headset(), Proofs::default(), 90).start(None);
    assert_eq!(rig.names(), ["Built-in"]);
    let skipped = Skipped { headset: "Headset".into(), using: "Built-in".into() };
    assert_eq!(rig.mics.untold(), Some(skipped));
    rig.mics.told();
    assert_eq!(rig.mics.untold(), None);
    let saved = rig.saved.lock().unwrap().clone();
    let again = Rig::new(headset(), saved, 90).start(None);
    assert_eq!((again.names(), again.mics.untold()), (vec!["Built-in".to_string()], None));
}

#[test]
fn a_headset_the_user_picked_is_used() {
    let rig = Rig::new(headset(), Proofs::default(), 90).start(Some("Headset"));
    assert_eq!((rig.names(), rig.mics.untold()), (vec!["Headset".to_string()], None));
}

#[test]
fn a_headset_is_used_when_there_is_nothing_else() {
    let only = vec![device("Headset", Link::Bluetooth, true), device("Virtual", Link::Other, false)];
    let rig = Rig::new(only, Proofs::default(), 90).start(None);
    assert_eq!((rig.names(), rig.mics.untold()), (vec!["Headset".to_string()], None));
}

#[test]
fn a_headset_that_connects_during_a_take_does_not_touch_it() {
    let rig = Rig::new(built_in(), Proofs::default(), 90).start(None);
    let (tx, mut rx) = mpsc::channel(4_096);
    rig.mics.press(rig.clock.now());
    let capture = rig.mics.start(tx);
    *rig.fake.list.lock().unwrap() = vec![device("Desk", Link::Usb, true)];
    rig.mics.refresh();
    rig.hear(500, VOICE);
    assert_eq!(rig.names(), ["Built-in"]);
    rig.mics.stop(capture.id);
    rig.settled();
    assert_eq!(rig.names(), ["Built-in", "Desk"], "it moves when the take is over");
    assert_eq!(std::iter::from_fn(|| rx.try_recv().ok()).map(|c| c.samples.len()).sum::<usize>(), 1_000 * 16);
}

#[test]
fn unplugging_ends_the_audio_and_the_next_take_has_another_microphone() {
    let rig = Rig::new(built_in(), Proofs::default(), 90).start(None);
    let (tx, mut rx) = mpsc::channel(4_096);
    rig.mics.press(rig.clock.now());
    let capture = rig.mics.start(tx);
    rig.hear(700, VOICE);
    rig.fake.opened.lock().unwrap().last().unwrap().1.unplug();
    *rig.fake.list.lock().unwrap() = vec![device("Webcam", Link::Usb, true)];
    let heard = until_closed(&mut rx);
    assert_eq!(heard, (500 + 700) * 16, "all of it arrives, then the channel closes");
    rig.mics.lost(capture.id);
    rig.mics.stop(capture.id);
    rig.mics.tick(rig.clock.now());
    rig.settled();
    assert_eq!(rig.names(), ["Built-in", "Webcam"]);
}

#[test]
fn a_microphone_pulled_out_and_put_back_is_opened_again() {
    let rig = Rig::new(built_in(), Proofs::default(), 90).start(None);
    rig.fake.opened.lock().unwrap().last().unwrap().1.unplug();
    rig.mics.refresh();
    rig.settled();
    assert_eq!(rig.names(), ["Built-in", "Built-in"], "the list is the same, the old stream is dead");
    rig.mics.refresh();
    assert_eq!(rig.names().len(), 2, "a live one is left alone");
}

#[test]
fn a_microphone_that_died_while_nobody_talked_is_opened_again_by_the_key() {
    let rig = Rig::new(built_in(), Proofs::default(), 90).start(None);
    // The laptop slept: no error, and no audio since.
    rig.clock.advance(3_600_000);
    let (tx, mut rx) = mpsc::channel(4_096);
    rig.mics.press(rig.clock.now());
    let capture = rig.mics.start(tx);
    rig.settled();
    assert!(!capture.live);
    rig.hear(300, VOICE);
    assert!(rx.try_recv().is_ok());
    assert_eq!(rig.names().len(), 2);
}

#[test]
fn no_microphone_closes_the_channel_and_says_why() {
    let rig = Rig::new(Vec::new(), Proofs::default(), 90).start(None);
    let (tx, mut rx) = mpsc::channel(4);
    rig.mics.press(rig.clock.now());
    rig.mics.start(tx);
    assert_eq!(until_closed(&mut rx), 0);
    assert_eq!(rig.mics.error().as_deref(), Some("no such microphone"));
}

#[test]
fn a_microphone_connected_late_is_found_by_the_next_test_and_the_next_take() {
    // Nobody says that the devices changed: both look again by themselves.
    for test in [true, false] {
        let rig = Rig::new(Vec::new(), Proofs::default(), 90).start(None);
        let (tx, mut rx) = mpsc::channel(4_096);
        rig.mics.start_test(tx).unwrap();
        assert_eq!(until_closed(&mut rx), 0, "there is none yet");
        *rig.fake.list.lock().unwrap() = built_in();
        let (tx, mut rx) = mpsc::channel(4_096);
        if test {
            rig.mics.start_test(tx).unwrap();
        } else {
            rig.mics.press(rig.clock.now());
            rig.mics.start(tx);
        }
        rig.settled();
        assert_eq!(rig.names(), ["Built-in"]);
        rig.hear(100, VOICE);
        assert!(rx.try_recv().is_ok());
    }
}

/// A device that hangs while it opens, as a sound server can.
struct Stuck(Mutex<std::sync::mpsc::Receiver<()>>);

impl Devices for Stuck {
    fn list(&self) -> Result<List> {
        Ok(built_in())
    }
    fn open(&self, _: Option<&DeviceInfo>) -> Result<MicSource> {
        self.0.lock().unwrap().recv_timeout(PATIENCE * 4).ok();
        anyhow::bail!("stuck")
    }
}

#[test]
fn a_device_that_hangs_while_it_opens_does_not_hold_up_a_take() {
    let (release, gate) = std::sync::mpsc::channel();
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mics = Mics::new(Stuck(Mutex::new(gate)), Proofs::default(), |_| {});
        mics.choose(None);
        for _ in 0..2 {
            mics.press(Instant::now());
            let c = mics.start(mpsc::channel(4).0);
            assert!(!c.live);
            mics.quiet_for(c.id);
            mics.refresh();
            mics.tick(Instant::now());
            let _ = (mics.name(), mics.error(), mics.is_open(), mics.untold());
            mics.lost(c.id);
            mics.stop(c.id);
        }
        done.send(()).unwrap();
    });
    let went_on = finished.recv_timeout(PATIENCE);
    drop(release);
    assert!(went_on.is_ok(), "a call waited for the device");
}

#[test]
fn the_wait_of_the_start_sound_holds_nothing_else_back() {
    let rig = Rig::new(built_in(), proven(3), 90).start(None);
    let (tx, mut rx) = mpsc::channel(4_096);
    rig.mics.press(rig.clock.now());
    let c = rig.mics.start(tx);
    assert!(!rig.mics.quiet_for(c.id).is_zero());
    assert!(c.live, "the take counts as recording at once");
    assert_eq!(rx.try_recv().unwrap().samples.len(), 500 * 16, "and has the half second before the key");
    rig.hear(10, VOICE);
    assert_eq!(rx.try_recv().unwrap().samples.len(), 10 * 16);
}

#[test]
fn an_old_take_cannot_stop_a_newer_one_and_a_test_cannot_take_its_audio() {
    let rig = Rig::new(built_in(), Proofs::default(), 90).start(None);
    let (tx, mut rx) = mpsc::channel(4_096);
    let test = rig.mics.start_test(tx).unwrap();
    rig.hear(100, ROOM);
    assert!(rx.try_recv().is_ok());
    let (tx, _old) = mpsc::channel(4_096);
    let first = rig.mics.start(tx);
    let (tx, mut rx) = mpsc::channel(4_096);
    let second = rig.mics.start(tx);
    assert_eq!((rig.mics.stop(test), rig.mics.stop(first.id)), (None, None));
    assert!(rig.mics.start_test(mpsc::channel(1).0).is_none());
    rig.hear(100, ROOM);
    assert!(rx.try_recv().is_ok());
    rig.mics.stop(second.id);
    assert!(rig.mics.start_test(mpsc::channel(1).0).is_some());
}

#[test]
fn the_start_sound_waits_until_no_first_word_is_looked_for() {
    let ms = Duration::from_millis;
    let shadow = Rig::new(built_in(), proven(3), 90).start(None);
    shadow.mics.press(shadow.clock.now());
    shadow.clock.advance(30);
    let c = shadow.mics.start(mpsc::channel(64).0);
    // The first sound came 10 ms after the 90.
    assert_eq!(shadow.mics.quiet_for(c.id), ms(100 + MARGIN_MS - 30));
    let first = Rig::new(built_in(), Proofs::default(), 90).start(None);
    first.mics.press(first.clock.now());
    let c = first.mics.start(mpsc::channel(64).0);
    assert_eq!(first.mics.quiet_for(c.id), ms(100 + MARGIN_MS), "the first take after an opening is judged too");
    let slow = Rig::new(built_in(), Proofs::default(), 900).start(None);
    slow.take(300);
    slow.mics.press(slow.clock.now());
    let c = slow.mics.start(mpsc::channel(64).0);
    assert_eq!(slow.mics.quiet_for(c.id), Duration::ZERO, "it will not close, so nothing is lost by a sound");
    let closed = Rig::new(built_in(), proven(CLEAN_TAKES), 90).start(None);
    closed.mics.press(closed.clock.now());
    let c = closed.mics.start(mpsc::channel(64).0);
    assert_eq!(closed.mics.quiet_for(c.id), ms(MARGIN_MS));
}
