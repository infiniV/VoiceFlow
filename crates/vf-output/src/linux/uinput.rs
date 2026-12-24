use std::sync::Mutex;
use std::time::Duration;

use evdev::uinput::VirtualDevice;
use evdev::{AttributeSet, EventType, InputEvent, KeyCode};
use vf_core::{InjectMethod, PasteChord, Result};

use super::keys::{Key, chord_keys};
use crate::pipeline::Injector;

/// Time the compositor needs to pick up a new uinput device before its first key.
const SETTLE: Duration = Duration::from_millis(250);

/// In-process `/dev/uinput` keyboard. Codes are US positions; Insert and the modifiers are layout-independent.
pub(crate) struct Uinput {
    dev: Mutex<Option<VirtualDevice>>,
}

fn code(key: Key) -> KeyCode {
    match key {
        Key::Insert => KeyCode::KEY_INSERT,
        Key::V => KeyCode::KEY_V,
        Key::Shift => KeyCode::KEY_LEFTSHIFT,
        Key::Ctrl => KeyCode::KEY_LEFTCTRL,
    }
}

impl Uinput {
    pub fn new() -> Uinput {
        Uinput { dev: Mutex::new(None) }
    }

    fn open() -> Result<VirtualDevice> {
        let mut keys = AttributeSet::<KeyCode>::new();
        for k in [Key::Insert, Key::V, Key::Shift, Key::Ctrl] {
            keys.insert(code(k));
        }
        let dev = VirtualDevice::builder()?.name("VoiceFlow paste").with_keys(&keys)?.build()?;
        std::thread::sleep(SETTLE);
        Ok(dev)
    }
}

impl Injector for Uinput {
    fn method(&self) -> InjectMethod {
        InjectMethod::Uinput
    }

    fn paste(&self, chord: PasteChord) -> Result<()> {
        let mut guard = self.dev.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            *guard = Some(Self::open()?);
        }
        let dev = guard.as_mut().expect("opened");
        let (mods, key) = chord_keys(chord);
        let ev = |k: Key, v: i32| InputEvent::new(EventType::KEY.0, code(k).code(), v);
        let mut events: Vec<InputEvent> = mods.iter().map(|&m| ev(m, 1)).collect();
        events.extend([ev(key, 1), ev(key, 0)]);
        events.extend(mods.iter().rev().map(|&m| ev(m, 0)));
        for e in events {
            if let Err(err) = dev.emit(&[e]) {
                *guard = None;
                return Err(err.into());
            }
        }
        Ok(())
    }
}
