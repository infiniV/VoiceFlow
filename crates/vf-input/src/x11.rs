use crate::HotkeyEvent;
use crate::keys::{DIGITS, F_KEYS, LETTERS};
use crate::matcher::Matcher;
use anyhow::Context;
use handy_keys::{Key, Modifiers};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xinput::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    ClientMessageEvent, ConnectionExt as _, CreateWindowAux, EventMask, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;

/// Unblocks the event thread so it can see the stop flag.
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

/// Listens to XInput2 raw key events on the root window: passive, no grab, modifier-only chords
/// work. Under XWayland it only sees keys while an X11 window has focus.
pub fn spawn(
    matcher: Arc<Mutex<Matcher>>,
    events: mpsc::UnboundedSender<HotkeyEvent>,
    stop: Arc<AtomicBool>,
) -> anyhow::Result<Waker> {
    let (conn, screen) = x11rb::connect(None).context("connect to the X server")?;
    let conn = Arc::new(conn);
    conn.xinput_xi_query_version(2, 2)?.reply().context("XInput2 2.2 missing")?;
    let setup = conn.setup();
    let root = setup.roots[screen].root;
    let (min, max) = (setup.min_keycode, setup.max_keycode);
    let map = conn.get_keyboard_mapping(min, max - min + 1)?.reply()?;
    let per = usize::from(map.keysyms_per_keycode).max(1);
    let keysym_of = move |code: u32| -> Option<u32> {
        let i = usize::try_from(code).ok()?.checked_sub(usize::from(min))? * per;
        map.keysyms.get(i).copied()
    };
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

    let thread_conn = conn.clone();
    std::thread::Builder::new().name("vf-input-x11".into()).spawn(move || {
        let mut mods = Modifiers::empty();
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
            let key = match keysym_of(code).and_then(classify) {
                Some(Sym::Mod(m)) => {
                    mods.set(m, down);
                    None
                }
                Some(Sym::Key(k)) => Some(k),
                None => continue,
            };
            let out = match matcher.lock() {
                Ok(mut m) => m.feed(mods, key, down),
                Err(_) => return,
            };
            for ev in out {
                if events.send(ev).is_err() {
                    return;
                }
            }
        }
    })?;
    Ok(Waker { conn, window })
}
