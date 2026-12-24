use crate::HotkeyEvent;
use crate::keys::{DIGITS, F_KEYS, LETTERS};
use crate::matcher::Matcher;
use crate::physical::Keys;
use anyhow::Context;
use handy_keys::{Key, Modifiers};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use vf_core::Chord;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xinput::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    ClientMessageEvent, ConnectionExt as _, CreateWindowAux, EventMask, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;

pub struct Waker {
    conn: Arc<RustConnection>,
    window: Window,
}

impl Waker {
    pub fn wake(&self) {
        let ev = ClientMessageEvent::new(32, self.window, x11rb::NONE, [0u32; 5]);
        let _ = self.conn.send_event(false, self.window, EventMask::NO_EVENT, ev);
        let _ = self.conn.flush();
    }
}

enum Sym {
    Mod(Modifiers),
    Key(Key),
}

/// Keysym to handy-keys key or side-specific modifier. Latin-1 keysyms equal their ASCII code.
fn classify(keysym: u32) -> Option<Sym> {
    use Key as K;
    let key = match keysym {
        0xffe1 => return Some(Sym::Mod(Modifiers::SHIFT_LEFT)),
        0xffe2 => return Some(Sym::Mod(Modifiers::SHIFT_RIGHT)),
        0xffe3 => return Some(Sym::Mod(Modifiers::CTRL_LEFT)),
        0xffe4 => return Some(Sym::Mod(Modifiers::CTRL_RIGHT)),
        0xffe9 => return Some(Sym::Mod(Modifiers::OPT_LEFT)),
        0xffea | 0xfe03 => return Some(Sym::Mod(Modifiers::OPT_RIGHT)),
        0xffeb | 0xffe7 => return Some(Sym::Mod(Modifiers::CMD_LEFT)),
        0xffec | 0xffe8 => return Some(Sym::Mod(Modifiers::CMD_RIGHT)),
        0xffbe..=0xffd5 => F_KEYS[(keysym - 0xffbe) as usize],
        0x20 => K::Space,
        0xff09 => K::Tab,
        0xff0d => K::Return,
        0xff1b => K::Escape,
        0xff63 => K::Insert,
        0xff13 => K::Pause,
        0xff14 => K::ScrollLock,
        0xffe5 => K::CapsLock,
        0x30..=0x39 => DIGITS[(keysym - 0x30) as usize],
        0x41..=0x5a => LETTERS[(keysym - 0x41) as usize],
        0x61..=0x7a => LETTERS[(keysym - 0x61) as usize],
        0x2d => K::Minus,
        0x3d => K::Equal,
        0x5b => K::LeftBracket,
        0x5d => K::RightBracket,
        0x5c => K::Backslash,
        0x3b => K::Semicolon,
        0x27 => K::Quote,
        0x2c => K::Comma,
        0x2e => K::Period,
        0x2f => K::Slash,
        0x60 => K::Grave,
        _ => return None,
    };
    Some(Sym::Key(key))
}

/// The first keysym of every keycode.
#[derive(Clone)]
struct Layout {
    min: u8,
    per: usize,
    keysyms: Arc<[u32]>,
}

impl Layout {
    fn sym(&self, code: u32) -> Option<Sym> {
        let i = usize::try_from(code).ok()?.checked_sub(usize::from(self.min))? * self.per;
        classify(*self.keysyms.get(i)?)
    }
}

/// What one raw key event means to the hotkeys. The events don't carry the modifiers, so the matcher keeps count.
fn heard(m: &mut Matcher, layout: &Layout, code: u32, down: bool) -> Vec<HotkeyEvent> {
    let key = match layout.sym(code) {
        Some(Sym::Mod(x)) => {
            m.mods.set(x, down);
            None
        }
        Some(Sym::Key(k)) => Some(k),
        None => return vec![],
    };
    m.feed(m.mods, key, down)
}

/// What the X server itself has down (XQueryKeymap), however many events got lost.
pub struct Keymap {
    conn: Arc<RustConnection>,
    layout: Layout,
}

/// The modifiers and keys whose bits are set in a 256-bit key map.
fn down_in(bits: &[u8; 32], layout: &Layout) -> (Modifiers, Vec<Key>) {
    let (mut mods, mut keys) = (Modifiers::empty(), Vec::new());
    for code in (0..256u32).filter(|c| bits[(c / 8) as usize] & (1 << (c % 8)) != 0) {
        match layout.sym(code) {
            Some(Sym::Mod(m)) => mods |= m,
            Some(Sym::Key(k)) => keys.push(k),
            None => {}
        }
    }
    (mods, keys)
}

impl Keymap {
    fn now(&self) -> Option<(Modifiers, Vec<Key>)> {
        Some(down_in(&self.conn.query_keymap().ok()?.reply().ok()?.keys, &self.layout))
    }
}

impl Keys for Keymap {
    fn down(&mut self, key: vf_core::Key) -> Option<bool> {
        let want = crate::keys::to_hotkey(&Chord(vec![key]))?;
        let (mods, keys) = self.now()?;
        Some(match want.key {
            Some(k) => keys.contains(&k),
            None => mods.intersects(want.modifiers),
        })
    }

    fn modifiers(&mut self) -> Option<Modifiers> {
        Some(self.now()?.0)
    }
}

/// Listens to XInput2 raw key events on the root window: passive, no grab, modifier-only chords
/// work. Under XWayland it only sees keys while an X11 window has focus.
pub fn spawn(
    matcher: Arc<Mutex<Matcher>>,
    events: mpsc::UnboundedSender<HotkeyEvent>,
    stop: Arc<AtomicBool>,
) -> anyhow::Result<(Waker, Keymap)> {
    let (conn, screen) = x11rb::connect(None).context("connect to the X server")?;
    let conn = Arc::new(conn);
    conn.xinput_xi_query_version(2, 2)?.reply().context("XInput2 2.2 missing")?;
    let setup = conn.setup();
    let root = setup.roots[screen].root;
    let (min, max) = (setup.min_keycode, setup.max_keycode);
    let map = conn.get_keyboard_mapping(min, max - min + 1)?.reply()?;
    let layout = Layout { min, per: usize::from(map.keysyms_per_keycode).max(1), keysyms: map.keysyms.into() };
    conn.xinput_xi_select_events(
        root,
        &[xinput::EventMask {
            deviceid: xinput::Device::ALL_MASTER.into(),
            mask: vec![xinput::XIEventMask::RAW_KEY_PRESS | xinput::XIEventMask::RAW_KEY_RELEASE],
        }],
    )?
    .check()
    .context("select XInput2 raw key events")?;
    let window = conn.generate_id()?;
    conn.create_window(0, window, root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new())?;
    conn.flush()?;

    let keymap = Keymap { conn: conn.clone(), layout: layout.clone() };
    let thread_conn = conn.clone();
    std::thread::Builder::new().name("vf-input-x11".into()).spawn(move || {
        while !stop.load(Ordering::SeqCst) {
            let (code, down) = match thread_conn.wait_for_event() {
                Ok(Event::XinputRawKeyPress(e)) => (e.detail, true),
                Ok(Event::XinputRawKeyRelease(e)) => (e.detail, false),
                Ok(_) => continue,
                Err(e) => {
                    log::error!("hotkeys: X11 connection lost: {e}");
                    return;
                }
            };
            let Ok(mut m) = matcher.lock() else { return };
            let out = heard(&mut m, &layout, code, down);
            drop(m);
            for ev in out {
                if events.send(ev).is_err() {
                    return;
                }
            }
        }
    })?;
    Ok((Waker { conn, window }, keymap))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_map_names_modifiers_by_side_and_keys_by_their_first_symbol() {
        // Keycodes 8 to 11: Control_L, Super_L, F9, a; two symbols each.
        let layout = Layout { min: 8, per: 2, keysyms: [0xffe3, 0, 0xffeb, 0, 0xffc6, 0, 0x61, 0x41].into() };
        let mut bits = [0u8; 32];
        assert_eq!(down_in(&bits, &layout), (Modifiers::empty(), vec![]));
        bits[1] = 0b1111;
        let mods = Modifiers::CTRL_LEFT | Modifiers::CMD_LEFT;
        assert_eq!(down_in(&bits, &layout), (mods, vec![Key::F9, Key::A]));
        bits = [0xff; 32];
        assert_eq!(down_in(&bits, &layout).0, mods, "codes outside the layout are nothing");
    }

    /// XTest and a uinput keyboard come in as raw events like any other.
    #[test]
    fn the_apps_own_paste_starts_nothing() {
        // Keycodes 8 to 10: Control_L, Shift_L, v.
        let layout = Layout { min: 8, per: 1, keysyms: [0xffe3, 0xffe1, 0x76].into() };
        let hotkeys = vf_core::Hotkeys {
            hold: Some("Ctrl+Shift".parse().unwrap()),
            toggle: None,
            fix_last: None,
            paste_last: None,
            language_hold: None,
            method: vf_core::MethodPref::Auto,
        };
        let mut m = Matcher::new(&hotkeys);
        let keys = [(8, true), (9, true), (10, true), (10, false), (9, false), (8, false)];
        let events: Vec<_> = keys.into_iter().flat_map(|(code, down)| heard(&mut m, &layout, code, down)).collect();
        let edges = crate::hands::echo(&events, "Ctrl+Shift", vf_core::PasteChord::CtrlShiftV, None);
        assert_eq!(edges, [(2, 0), (2, 2)]);
    }
}
