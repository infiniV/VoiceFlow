//! A keyboard of our own on `/dev/uinput`, for GNOME and KDE, which let no program send keys to a window. It has only
//! the keys of the paste chord, it exists from shortly before a paste until shortly after, and it never leaves a key
//! down.

use std::fs::File;
use std::io::{self, Write};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use evdev::uinput::VirtualDevice;
use evdev::{AttributeSet, EventType, KeyCode, SynchronizationCode};
use vf_core::{InjectMethod, PasteChord, Result};

use super::keys::chord_keys;
use super::layout::{Codes, Found, Look};
use crate::pipeline::{Injector, Said};

/// The desktop finds a new keyboard through udev and opens it; what is pressed before that is lost. Nothing tells a
/// program when it has.
const SETTLE: Duration = Duration::from_millis(300);
/// How long the keyboard stays after the last key: the desktop has read everything, and the next part of a long text
/// finds it ready.
const LINGER: Duration = Duration::from_secs(2);
/// Between two events, so each is a frame of its own.
const STEP: Duration = Duration::from_millis(4);

/// handy-keys, which reads `/dev/input` for the hotkey where that is allowed, skips keyboards with this prefix. So the
/// app never hears its own paste as the hotkey.
const NAME: &str = "handy-keys passthrough: VoiceFlow paste";

const NO_LAYOUT: &str = "VoiceFlow can't tell which of your keyboard layouts is on.";

/// Where the events go. The kernel reads them from `out`; dropping `device` unplugs the keyboard.
struct Board {
    out: Box<dyn Write + Send>,
    codes: Codes,
    plugged_in: Instant,
    last_used: Instant,
    _device: Option<VirtualDevice>,
}

impl Board {
    fn new(out: Box<dyn Write + Send>, codes: Codes, device: Option<VirtualDevice>) -> Board {
        let now = Instant::now();
        Board { out, codes, plugged_in: now, last_used: now, _device: device }
    }

    fn key(&mut self, code: u16, down: bool) -> io::Result<()> {
        let mut frame = Vec::with_capacity(48);
        for (kind, code, value) in [
            (EventType::KEY.0, code, i32::from(down)),
            (EventType::SYNCHRONIZATION.0, SynchronizationCode::SYN_REPORT.0, 0),
        ] {
            // `struct input_event`: a time the kernel fills in, then type, code and value.
            frame.extend([0; size_of::<libc::timeval>()]);
            frame.extend(kind.to_ne_bytes());
            frame.extend(code.to_ne_bytes());
            frame.extend(value.to_ne_bytes());
        }
        self.out.write_all(&frame)
    }
}

/// Keys that are down. However the paste ends, a panic included, they come up again, last one first.
struct Held<'a> {
    board: &'a mut Board,
    down: Vec<u16>,
}

impl Held<'_> {
    fn press(&mut self, code: u16) -> io::Result<()> {
        // Noted first: a press that failed may still have arrived.
        self.down.push(code);
        self.board.key(code, true)
    }

    fn release(&mut self) -> io::Result<()> {
        let mut result = Ok(());
        while let Some(code) = self.down.pop() {
            result = self.board.key(code, false).and(result);
        }
        result
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        if let Err(e) = self.release() {
            log::warn!("releasing the paste keys: {e}");
        }
    }
}

type Open = Box<dyn Fn(&Codes) -> Result<Board> + Send + Sync>;

pub(crate) struct Uinput {
    board: Arc<Mutex<Option<Board>>>,
    open: Open,
    look: Look,
}

fn plug_in(codes: &Codes) -> Result<Board> {
    let keys: AttributeSet<KeyCode> = codes.all().into_iter().map(KeyCode::new).collect();
    let device = VirtualDevice::builder().context("opening /dev/uinput")?.name(NAME).with_keys(&keys)?.build()?;
    let out = File::from(rustix::io::fcntl_dupfd_cloexec(&device, 0)?);
    Ok(Board::new(Box::new(out), *codes, Some(device)))
}

impl Uinput {
    /// `look` finds the codes of the paste keys in the user's layout.
    pub fn new(look: Look) -> Uinput {
        Self::with(plug_in, look)
    }

    fn with(open: impl Fn(&Codes) -> Result<Board> + Send + Sync + 'static, look: Look) -> Uinput {
        Uinput { board: Arc::default(), open: Box::new(open), look }
    }

    /// The keyboard, plugged in if it is not there or has other keys than the layout needs now.
    fn board(&self) -> Result<MutexGuard<'_, Option<Board>>> {
        let codes = match (self.look)()? {
            Found::Codes(codes) => codes,
            Found::Depends => bail!(Said(NO_LAYOUT)),
        };
        let mut slot = lock(&self.board);
        if slot.as_ref().is_none_or(|b| b.codes != codes) {
            *slot = Some((self.open)(&codes)?);
            self.unplug_when_idle();
        }
        Ok(slot)
    }

    fn unplug_when_idle(&self) {
        let slot = Arc::downgrade(&self.board);
        std::thread::spawn(move || {
            loop {
                let Some(slot) = slot.upgrade() else { return };
                let left = match &*lock(&slot) {
                    None => return,
                    Some(board) => LINGER.saturating_sub(board.last_used.elapsed()),
                };
                if left.is_zero() {
                    *lock(&slot) = None;
                    return;
                }
                drop(slot);
                std::thread::sleep(left);
            }
        });
    }
}

fn lock(slot: &Mutex<Option<Board>>) -> MutexGuard<'_, Option<Board>> {
    slot.lock().unwrap_or_else(|e| e.into_inner())
}

impl Injector for Uinput {
    fn method(&self) -> InjectMethod {
        InjectMethod::Uinput
    }

    fn knows_the_keys(&self) -> bool {
        !matches!((self.look)(), Ok(Found::Depends))
    }

    fn get_ready(&self) -> Result<()> {
        let left = {
            let mut slot = self.board()?;
            let board = slot.as_mut().context("no keyboard")?;
            board.last_used = Instant::now();
            SETTLE.saturating_sub(board.plugged_in.elapsed())
        };
        std::thread::sleep(left);
        Ok(())
    }

    fn paste(&self, chord: PasteChord) -> Result<()> {
        self.get_ready()?;
        let mut slot = lock(&self.board);
        let board = slot.as_mut().context("the keyboard went away")?;
        let codes = board.codes;
        let (mods, key) = chord_keys(chord);
        let mut held = Held { board, down: Vec::new() };
        let result = (|| {
            for &m in mods {
                held.press(codes.of(m))?;
                std::thread::sleep(STEP);
            }
            held.press(codes.of(key))?;
            std::thread::sleep(STEP);
            held.release()
        })();
        drop(held);
        match result {
            Ok(()) => board.last_used = Instant::now(),
            // Unplugging it lets go of everything it holds, whatever the writes above did.
            Err(_) => *slot = None,
        }
        result.context("writing to /dev/uinput")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    const CTRL: u16 = 29;
    const SHIFT: u16 = 42;
    const V: u16 = 47;
    const INSERT: u16 = 110;

    fn us() -> Result<Found> {
        Ok(Found::Codes(Codes::US))
    }

    /// A file in place of the device, and what a kernel would read from it: `(code, down)`, one per frame.
    struct Fake {
        path: std::path::PathBuf,
        opened: Arc<Mutex<Vec<Instant>>>,
    }

    impl Fake {
        fn new(name: &str) -> Fake {
            let path = std::env::temp_dir().join(format!("vf-uinput-{}-{name}", std::process::id()));
            File::create(&path).unwrap();
            Fake { path, opened: Arc::default() }
        }

        fn uinput(
            &self,
            wrap: impl Fn(File) -> Box<dyn Write + Send> + Send + Sync + 'static,
            look: impl Fn() -> Result<Found> + Send + Sync + 'static,
        ) -> Uinput {
            let (path, opened) = (self.path.clone(), self.opened.clone());
            Uinput::with(
                move |codes| {
                    opened.lock().unwrap().push(Instant::now());
                    let file = File::options().append(true).open(&path)?;
                    Ok(Board::new(wrap(file), *codes, None))
                },
                Arc::new(look),
            )
        }

        fn keys(&self) -> Vec<(u16, bool)> {
            let mut bytes = Vec::new();
            File::open(&self.path).unwrap().read_to_end(&mut bytes).unwrap();
            let event = size_of::<libc::input_event>();
            assert_eq!(bytes.len() % (2 * event), 0, "half a frame");
            bytes
                .chunks(2 * event)
                .map(|frame| {
                    let at = |event: &[u8]| {
                        let e = &event[size_of::<libc::timeval>()..];
                        let short = |i: usize| u16::from_ne_bytes([e[i], e[i + 1]]);
                        (short(0), short(2), i32::from_ne_bytes([e[4], e[5], e[6], e[7]]))
                    };
                    let (key, end) = (at(&frame[..event]), at(&frame[event..]));
                    assert_eq!((key.0, end), (1, (0, 0, 0)), "a key, then the end of its frame");
                    (key.1, key.2 == 1)
                })
                .collect()
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            std::fs::remove_file(&self.path).ok();
        }
    }

    /// Nothing is down at the end, and nothing comes up that was not down.
    #[track_caller]
    fn all_up(keys: &[(u16, bool)]) {
        let mut down = Vec::new();
        for &(code, pressed) in keys {
            match down.iter().position(|&d| d == code) {
                Some(i) if !pressed => drop(down.remove(i)),
                None if pressed => down.push(code),
                _ => panic!("{code} out of turn in {keys:?}"),
            }
        }
        assert!(down.is_empty(), "still down: {down:?}");
    }

    #[test]
    fn every_chord_goes_down_in_order_and_comes_up_in_reverse() {
        for (chord, want) in [
            (PasteChord::CtrlV, vec![CTRL, V]),
            (PasteChord::CtrlShiftV, vec![CTRL, SHIFT, V]),
            (PasteChord::ShiftInsert, vec![SHIFT, INSERT]),
        ] {
            let fake = Fake::new(&format!("{chord:?}"));
            fake.uinput(|f| Box::new(f), us).paste(chord).unwrap();
            let down = want.iter().map(|&k| (k, true));
            assert_eq!(fake.keys(), down.chain(want.iter().rev().map(|&k| (k, false))).collect::<Vec<_>>());
        }
    }

    #[test]
    fn the_first_key_waits_until_a_slow_desktop_has_seen_the_keyboard() {
        /// Notes when the first key arrives.
        struct Timed(File, Arc<Mutex<Option<Instant>>>);
        impl Write for Timed {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                self.1.lock().unwrap().get_or_insert_with(Instant::now);
                self.0.write(buf)
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let (fake, first) = (Fake::new("slow"), Arc::new(Mutex::new(None)));
        let note = first.clone();
        let u = fake.uinput(move |f| Box::new(Timed(f, note.clone())), us);
        u.get_ready().unwrap();
        assert_eq!(fake.keys(), [], "getting ready presses nothing");
        u.paste(PasteChord::CtrlV).unwrap();
        u.paste(PasteChord::CtrlV).unwrap();
        let opened = fake.opened.lock().unwrap().clone();
        assert_eq!(opened.len(), 1, "one keyboard for pastes that come close together");
        assert!(first.lock().unwrap().unwrap() - opened[0] >= SETTLE);
        all_up(&fake.keys());
        assert_eq!(fake.keys().len(), 8);
    }

    #[test]
    fn the_keyboard_is_gone_soon_after_the_last_key() {
        let fake = Fake::new("linger");
        let u = fake.uinput(|f| Box::new(f), us);
        u.paste(PasteChord::CtrlV).unwrap();
        assert!(lock(&u.board).is_some(), "the desktop may still be reading");
        std::thread::sleep(LINGER + Duration::from_millis(200));
        assert!(lock(&u.board).is_none());
        u.paste(PasteChord::CtrlV).unwrap();
        assert_eq!(fake.opened.lock().unwrap().len(), 2);
    }

    /// Fails or panics at the nth frame, and works again after it.
    struct Breaks {
        file: File,
        left: usize,
        panics: bool,
    }

    impl Write for Breaks {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.left = self.left.wrapping_sub(1);
            match self.left {
                0 if self.panics => panic!("half way"),
                0 => Err(io::Error::other("half way")),
                _ => self.file.write(buf),
            }
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn nothing_stays_down_when_a_paste_breaks_half_way() {
        for panics in [false, true] {
            for left in 1..=3 {
                let fake = Fake::new(&format!("breaks-{panics}-{left}"));
                let u = fake.uinput(move |file| Box::new(Breaks { file, left, panics }), us);
                let paste = std::panic::AssertUnwindSafe(|| u.paste(PasteChord::CtrlShiftV));
                let failed = std::panic::catch_unwind(paste).map_or(true, |r| r.is_err());
                assert!(failed);
                let keys = fake.keys();
                let down: Vec<u16> = keys.iter().filter(|k| k.1).map(|k| k.0).collect();
                assert_eq!(down, [CTRL, SHIFT, V][..left - 1]);
                for code in down {
                    assert_eq!(keys.iter().rfind(|k| k.0 == code), Some(&(code, false)), "{keys:?}");
                }
            }
        }
    }

    #[test]
    fn it_presses_the_keys_of_the_layout_that_is_on() {
        let fake = Fake::new("layout");
        let now = Arc::new(Mutex::new(Codes::US));
        let look = now.clone();
        let u = fake.uinput(|f| Box::new(f), move || Ok(Found::Codes(*look.lock().unwrap())));
        u.paste(PasteChord::CtrlV).unwrap();
        let dvorak = Codes::US.with_v(52);
        *now.lock().unwrap() = dvorak;
        u.paste(PasteChord::CtrlV).unwrap();
        let v: Vec<u16> = fake.keys().iter().filter(|k| k.1 && k.0 != CTRL).map(|k| k.0).collect();
        assert_eq!(v, [V, 52]);
        assert_eq!(fake.opened.lock().unwrap().len(), 2, "a keyboard has only the keys it needs");
    }

    #[test]
    fn a_layout_nobody_knows_presses_nothing_and_says_why() {
        let fake = Fake::new("unknown");
        let u = fake.uinput(|f| Box::new(f), || Ok(Found::Depends));
        let e = u.paste(PasteChord::CtrlV).unwrap_err();
        assert_eq!(e.downcast_ref::<Said>().map(|s| s.0), Some(NO_LAYOUT));
        assert!(!u.knows_the_keys());
        assert!(fake.keys().is_empty() && fake.opened.lock().unwrap().is_empty());
    }

    #[test]
    fn the_kernel_takes_the_name_and_handy_keys_skips_it() {
        assert!(NAME.starts_with("handy-keys passthrough: "), "CLONE_NAME_PREFIX in handy-keys' linux listener");
        // evdev panics on 79 bytes or more.
        assert!(NAME.len() < 79);
    }
}
