use std::sync::Mutex;

use anyhow::{Context, anyhow};
use vf_core::{AppId, InjectMethod, PasteChord, Result};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, KEY_PRESS_EVENT, KEY_RELEASE_EVENT, Keycode, Window};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

use super::keys::{Key, chord_keys};
use crate::pipeline::Injector;

fn keysym(key: Key) -> u32 {
    match key {
        Key::Insert => 0xff63,
        Key::V => 0x0076,
        Key::Shift => 0xffe1,
        Key::Ctrl => 0xffe3,
    }
}

pub(crate) struct XTest {
    conn: Mutex<Option<(RustConnection, Window)>>,
}

impl XTest {
    pub fn new() -> XTest {
        XTest { conn: Mutex::new(None) }
    }
}

fn keycode(conn: &RustConnection, sym: u32) -> Result<Keycode> {
    let setup = conn.setup();
    let (min, max) = (setup.min_keycode, setup.max_keycode);
    let map = conn.get_keyboard_mapping(min, max - min + 1)?.reply()?;
    let per = map.keysyms_per_keycode as usize;
    map.keysyms
        .chunks(per.max(1))
        .position(|syms| syms.contains(&sym))
        .map(|i| min + i as u8)
        .ok_or_else(|| anyhow!("keysym {sym:#x} not in the keymap"))
}

impl Injector for XTest {
    fn method(&self) -> InjectMethod {
        InjectMethod::XTest
    }

    fn paste(&self, chord: PasteChord) -> Result<()> {
        let mut guard = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            let (conn, screen) = x11rb::connect(None).context("no X11 display")?;
            let root = conn.setup().roots[screen].root;
            conn.xtest_get_version(2, 2)?.reply().context("no XTEST extension")?;
            *guard = Some((conn, root));
        }
        let (conn, root) = guard.as_ref().expect("connected");
        let (mods, key) = chord_keys(chord);
        let send = |k: Key, kind: u8| -> Result<()> {
            conn.xtest_fake_input(kind, keycode(conn, keysym(k))?, 0, *root, 0, 0, 0)?;
            Ok(())
        };
        let result = (|| {
            for &m in mods {
                send(m, KEY_PRESS_EVENT)?;
            }
            send(key, KEY_PRESS_EVENT)?;
            send(key, KEY_RELEASE_EVENT)?;
            for &m in mods.iter().rev() {
                send(m, KEY_RELEASE_EVENT)?;
            }
            conn.get_input_focus()?.reply()?;
            Ok(())
        })();
        if result.is_err() {
            *guard = None;
        }
        result
    }
}

/// The active window, with its `WM_CLASS` class name as the app.
pub(crate) fn focused() -> Option<crate::Window> {
    let (conn, screen) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots[screen].root;
    let atom = conn.intern_atom(true, b"_NET_ACTIVE_WINDOW").ok()?.reply().ok()?.atom;
    let active = conn.get_property(false, root, atom, AtomEnum::WINDOW, 0, 1).ok()?.reply().ok()?;
    let window = active.value32()?.next().filter(|&w| w != 0)?;
    let class = conn.get_property(false, window, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256).ok()?.reply().ok()?;
    let pid = || {
        let atom = conn.intern_atom(true, b"_NET_WM_PID").ok()?.reply().ok()?.atom;
        conn.get_property(false, window, atom, AtomEnum::CARDINAL, 0, 1).ok()?.reply().ok()?.value32()?.next()
    };
    Some(crate::Window { id: window.to_string(), app: parse_wm_class(&class.value), pid: pid() })
}

fn parse_wm_class(raw: &[u8]) -> Option<AppId> {
    let mut parts = raw.split(|&b| b == 0).filter(|p| !p.is_empty());
    let instance = parts.next()?;
    let class = parts.next().unwrap_or(instance);
    Some(AppId(String::from_utf8_lossy(class).into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wm_class_prefers_class_over_instance() {
        assert_eq!(parse_wm_class(b"Navigator\0firefox\0"), Some(AppId("firefox".into())));
        assert_eq!(parse_wm_class(b"xterm\0"), Some(AppId("xterm".into())));
        assert_eq!(parse_wm_class(b""), None);
    }
}
