//! What the system itself says about the keys, apart from the events it sends. A release can get lost (a screen lock, an
//! unplugged keyboard, a busy hook); the key state can't.

use crate::Action;
use crate::matcher::Matcher;
use handy_keys::Modifiers;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use vf_core::{Chord, Key};

/// How often a held key is looked at.
pub const LOOK_EVERY: Duration = Duration::from_millis(25);
/// How long a key must read as up before its release counts as lost.
pub const UP_FOR: Duration = Duration::from_millis(200);

pub trait KeyState: Send {
    /// Whether `action`'s keys are down right now. `None` when the system can't tell.
    fn down(&mut self, action: Action) -> Option<bool>;
    /// The release of `action` never came. The source must stop thinking it is pressed, or it swallows the next press.
    fn release_was_lost(&mut self, _action: Action) {}
}

/// One system's key state.
pub(crate) trait Keys: Send {
    fn down(&mut self, key: Key) -> Option<bool>;
    /// The modifiers that are down, for a source that keeps count of them itself.
    fn modifiers(&mut self) -> Option<Modifiers> {
        None
    }
}

/// Down as [`Matcher`] sees it: a chord with a key ends when that key comes up, a chord of modifiers when any of them does.
/// Other keys on top of the chord don't matter.
pub(crate) fn chord_down(chord: &Chord, mut down: impl FnMut(Key) -> Option<bool>) -> Option<bool> {
    if let Some(key) = chord.key() {
        return down(key);
    }
    let mut any = false;
    for m in chord.modifiers() {
        if !down(m)? {
            return Some(false);
        }
        any = true;
    }
    any.then_some(true)
}

/// The key state behind a backend that matches raw keys.
pub(crate) struct Physical<K> {
    pub matcher: Arc<Mutex<Matcher>>,
    pub keys: K,
}

impl<K: Keys> KeyState for Physical<K> {
    fn down(&mut self, action: Action) -> Option<bool> {
        let chord = self.matcher.lock().ok()?.chord(action)?;
        chord_down(&chord, |k| self.keys.down(k))
    }

    fn release_was_lost(&mut self, action: Action) {
        let mods = self.keys.modifiers();
        if let Ok(mut m) = self.matcher.lock() {
            m.forget(action, mods);
        }
    }
}

/// The key state of this system, where one call answers it. X11 needs its connection: `x11::Keymap`.
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub(crate) struct System;

#[cfg(target_os = "windows")]
impl Keys for System {
    fn down(&mut self, key: Key) -> Option<bool> {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_INFORMATION};
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
        // Windows reports every key as up while the secure desktop or a window that runs as administrator is in front.
        // Such a process can't be opened for reading from here, so then the answer is "can't tell".
        // SAFETY: a null window or process is handled, `pid` is a live local, and the handle is closed once.
        unsafe {
            let window = GetForegroundWindow();
            if window.is_null() {
                return None;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            let process = OpenProcess(PROCESS_QUERY_INFORMATION, 0, pid);
            if process.is_null() {
                return None;
            }
            CloseHandle(process);
        }
        let either = match key {
            Key::Ctrl => [0x11; 2],
            Key::Shift => [0x10; 2],
            Key::Alt => [0x12; 2],
            Key::Super => [0x5B, 0x5C],
            k => [codes(k)?.windows?; 2],
        };
        // SAFETY: GetAsyncKeyState takes any key code and only reads.
        Some(either.iter().any(|c| unsafe { GetAsyncKeyState(i32::from(*c)) } < 0))
    }
}

#[cfg(target_os = "macos")]
impl Keys for System {
    fn down(&mut self, key: Key) -> Option<bool> {
        #[link(name = "ApplicationServices", kind = "framework")]
        unsafe extern "C" {
            fn CGEventSourceFlagsState(state: i32) -> u64;
            fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
        }
        #[link(name = "Carbon", kind = "framework")]
        unsafe extern "C" {
            fn IsSecureEventInputEnabled() -> u8;
        }
        const SESSION: i32 = 0;
        // SAFETY: the three calls take plain numbers and only read.
        unsafe {
            // A password field hides the keyboard from other apps.
            if IsSecureEventInputEnabled() != 0 {
                return None;
            }
            let flag = match key {
                Key::Ctrl => 0x4_0000,
                Key::Shift => 0x2_0000,
                Key::Alt => 0x8_0000,
                Key::Super => 0x10_0000,
                Key::Fn => 0x80_0000,
                k => return Some(CGEventSourceKeyState(SESSION, codes(k)?.macos?)),
            };
            Some(CGEventSourceFlagsState(SESSION) & flag != 0)
        }
    }
}

/// One key's number on Windows (virtual key) and macOS (`kVK_*`, by position on a US keyboard).
#[cfg(any(test, target_os = "windows", target_os = "macos"))]
#[cfg_attr(not(test), allow(dead_code, reason = "each system reads its own field; the tests read both"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Codes {
    windows: Option<u16>,
    macos: Option<u16>,
}

#[cfg(any(test, target_os = "windows", target_os = "macos"))]
fn codes(key: Key) -> Option<Codes> {
    use vf_core::NamedKey as N;
    const LETTERS: [u16; 26] = [
        0x00, 0x0B, 0x08, 0x02, 0x0E, 0x03, 0x05, 0x04, 0x22, 0x26, 0x28, 0x25, 0x2E, 0x2D, 0x1F, 0x23, 0x0C, 0x0F,
        0x01, 0x11, 0x20, 0x09, 0x0D, 0x07, 0x10, 0x06,
    ];
    const DIGITS: [u16; 10] = [0x1D, 0x12, 0x13, 0x14, 0x15, 0x17, 0x16, 0x1A, 0x1C, 0x19];
    const F_KEYS: [u16; 20] = [
        0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6D, 0x67, 0x6F, 0x69, 0x6B, 0x71, 0x6A, 0x40, 0x4F,
        0x50, 0x5A,
    ];
    let (windows, macos) = match key {
        Key::F(n @ 1..=24) => (Some(0x6F + u16::from(n)), F_KEYS.get(usize::from(n - 1)).copied()),
        Key::Char(c @ 'a'..='z') => {
            (Some(c.to_ascii_uppercase() as u16), LETTERS.get((c as u8 - b'a') as usize).copied())
        }
        Key::Char(c @ '0'..='9') => (Some(c as u16), DIGITS.get((c as u8 - b'0') as usize).copied()),
        Key::Char(c) => {
            let (w, m) = match c {
                '-' => (0xBD, 0x1B),
                '=' => (0xBB, 0x18),
                '[' => (0xDB, 0x21),
                ']' => (0xDD, 0x1E),
                '\\' => (0xDC, 0x2A),
                ';' => (0xBA, 0x29),
                '\'' => (0xDE, 0x27),
                ',' => (0xBC, 0x2B),
                '.' => (0xBE, 0x2F),
                '/' => (0xBF, 0x2C),
                '`' => (0xC0, 0x32),
                _ => return None,
            };
            (Some(w), Some(m))
        }
        Key::Named(n) => match n {
            N::Space => (Some(0x20), Some(0x31)),
            N::Insert => (Some(0x2D), Some(0x72)),
            N::Pause => (Some(0x13), None),
            N::ScrollLock => (Some(0x91), None),
            N::CapsLock => (Some(0x14), Some(0x39)),
            N::RightCtrl => (Some(0xA3), Some(0x3E)),
            N::RightAlt => (Some(0xA5), Some(0x3D)),
            N::Escape => (Some(0x1B), Some(0x35)),
            N::Enter => (Some(0x0D), Some(0x24)),
            N::Tab => (Some(0x09), Some(0x30)),
        },
        _ => return None,
    };
    Some(Codes { windows, macos })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn a_chord_is_down_until_the_key_that_ends_it_comes_up() {
        let down = |chord: &str, held: &[Key]| chord_down(&chord.parse().unwrap(), |k| Some(held.contains(&k)));
        assert_eq!(down("Ctrl+Super", &[Key::Ctrl, Key::Super]), Some(true));
        assert_eq!(down("Ctrl+Super", &[Key::Ctrl, Key::Super, Key::Shift]), Some(true), "another key on top");
        assert_eq!(down("Ctrl+Super", &[Key::Super]), Some(false));
        assert_eq!(down("Super+F9", &[Key::F(9)]), Some(true), "Super may come up first");
        assert_eq!(down("Super+F9", &[Key::Super]), Some(false));
        assert_eq!(chord_down(&"Ctrl+Fn".parse().unwrap(), |k| (k != Key::Fn).then_some(true)), None);
    }

    #[test]
    fn every_key_a_chord_can_name_has_its_own_number() {
        use vf_core::NamedKey::*;
        let named = [Space, Insert, Pause, ScrollLock, CapsLock, RightCtrl, RightAlt, Escape, Enter, Tab];
        let keys: Vec<Key> = (1..=24)
            .map(Key::F)
            .chain("abcdefghijklmnopqrstuvwxyz0123456789-=[]\\;',./`".chars().map(Key::Char))
            .chain(named.map(Key::Named))
            .collect();
        let all: Vec<Codes> = keys.iter().map(|k| codes(*k).unwrap_or_else(|| panic!("{k:?} has no number"))).collect();
        let windows: HashSet<u16> = all.iter().filter_map(|c| c.windows).collect();
        assert_eq!(windows.len(), keys.len(), "two keys share a Windows number");
        let macos: Vec<u16> = all.iter().filter_map(|c| c.macos).collect();
        assert_eq!(macos.iter().collect::<HashSet<_>>().len(), macos.len(), "two keys share a macOS number");
        assert_eq!(macos.len(), keys.len() - 6, "F21 to F24, Pause and Scroll Lock have none there");
    }
}
