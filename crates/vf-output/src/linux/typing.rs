//! "Type it out": the text as keystrokes, leaving the clipboard alone. Tries the in-process virtual keyboard with
//! a per-call keymap (the wtype technique), then the `wtype` binary, then XTest on X11.

use std::collections::HashMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, anyhow, bail};
use rustix::fs::{MemfdFlags, memfd_create};
use vf_core::{Capabilities, InjectMethod, Result, Session};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_manager_v1::{
    self, ZwpVirtualKeyboardManagerV1,
};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_v1::{self, ZwpVirtualKeyboardV1};
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{ConnectionExt as _, KEY_PRESS_EVENT, KEY_RELEASE_EVENT};
use x11rb::protocol::xtest::ConnectionExt as _;

use super::wtype::Wtype;
use crate::pipeline::Typer;

/// Distinct characters per uploaded keymap.
pub const MAX_KEYS: usize = 64;
/// Spacing between key events, so slow clients (Electron) keep up.
const KEY_GAP: Duration = Duration::from_millis(2);
const XK_RETURN: u32 = 0xff0d;
const XK_TAB: u32 = 0xff09;

/// The keysym that types `c`: Latin-1 as itself, other Unicode as `0x01000000 + codepoint`. A newline is `Return`
/// (only because the text holds one; nothing ever appends it, R17). Other control characters are dropped.
pub fn keysym(c: char) -> Option<u32> {
    let cp = c as u32;
    match c {
        '\n' => Some(XK_RETURN),
        '\t' => Some(XK_TAB),
        _ if c.is_control() => None,
        _ if (0x20..=0x7e).contains(&cp) || (0xa0..=0xff).contains(&cp) => Some(cp),
        _ => Some(0x0100_0000 + cp),
    }
}

/// One keymap upload and the keys typed under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    /// XKB keymap text: `<Kn>` = xkb code `8 + n` holds the n-th distinct keysym of this chunk.
    pub keymap: String,
    /// The keysym of each key slot, in slot order.
    pub keysyms: Vec<u32>,
    /// Evdev codes (xkb code - 8) to tap, in text order.
    pub keys: Vec<u32>,
}

/// Splits `text` into chunks of at most [`MAX_KEYS`] distinct keysyms, keeping text order.
pub fn plan(text: &str) -> Vec<Chunk> {
    let mut chunks = Vec::new();
    let mut syms: Vec<u32> = Vec::new();
    let mut slot: HashMap<u32, u32> = HashMap::new();
    let mut keys = Vec::new();
    for sym in text.chars().filter_map(keysym) {
        if !slot.contains_key(&sym) && syms.len() == MAX_KEYS {
            chunks.push(Chunk {
                keymap: keymap(&syms),
                keysyms: std::mem::take(&mut syms),
                keys: std::mem::take(&mut keys),
            });
            slot.clear();
        }
        let code = *slot.entry(sym).or_insert_with(|| {
            syms.push(sym);
            syms.len() as u32
        });
        keys.push(code);
    }
    if !keys.is_empty() {
        chunks.push(Chunk { keymap: keymap(&syms), keysyms: syms, keys });
    }
    chunks
}

fn keymap(syms: &[u32]) -> String {
    let mut s = String::from("xkb_keymap {\nxkb_keycodes \"vf\" {\nminimum = 8;\nmaximum = 255;\n");
    for i in 1..=syms.len() {
        s.push_str(&format!("<K{i}> = {};\n", i + 8));
    }
    s.push_str(
        "};\nxkb_types \"vf\" { include \"complete\" };\nxkb_compatibility \"vf\" { include \"complete\" };\nxkb_symbols \"vf\" {\n",
    );
    for (i, sym) in syms.iter().enumerate() {
        s.push_str(&format!("key <K{}> {{ [ {sym:#x} ] }};\n", i + 1));
    }
    s.push_str("};\n};\n");
    s
}

/// The typing ladder for this session.
pub(crate) struct LinuxTyper {
    methods: Vec<InjectMethod>,
}

impl LinuxTyper {
    pub fn new(caps: &Capabilities) -> LinuxTyper {
        LinuxTyper { methods: ladder(caps, Wtype::available()) }
    }
}

fn ladder(caps: &Capabilities, wtype_on_path: bool) -> Vec<InjectMethod> {
    let wayland = matches!(caps.session, Session::Wayland { .. });
    let mut methods = Vec::new();
    if caps.inject.contains(&InjectMethod::VirtualKeyboard) {
        methods.push(InjectMethod::VirtualKeyboard);
    }
    if wayland && (caps.inject.contains(&InjectMethod::WtypeBin) || wtype_on_path) {
        methods.push(InjectMethod::WtypeBin);
    }
    if caps.inject.contains(&InjectMethod::XTest) {
        methods.push(InjectMethod::XTest);
    }
    methods
}

impl Typer for LinuxTyper {
    fn type_text(&self, text: &str) -> Result<InjectMethod> {
        let chunks = plan(text);
        let mut errors = Vec::new();
        for &method in &self.methods {
            if chunks.is_empty() {
                return Ok(method);
            }
            let result = match method {
                InjectMethod::VirtualKeyboard => type_vk(&chunks),
                InjectMethod::WtypeBin => type_wtype(text),
                InjectMethod::XTest => type_xtest(text),
                other => Err(anyhow!("{other:?} cannot type text")),
            };
            match result {
                Ok(()) => return Ok(method),
                Err(e) => {
                    log::warn!("typing via {method:?} failed: {e:#}");
                    errors.push(format!("{method:?}: {e:#}"));
                }
            }
        }
        if errors.is_empty() {
            bail!("no typing method on this desktop (needs a virtual keyboard, wtype or XTest)");
        }
        bail!("{}", errors.join("; "))
    }
}

struct St;

/// One-shot virtual keyboard: each chunk's keymap is uploaded, its keys tapped, and the keyboard is destroyed at
/// the end, so the paste injector's own keyboard (and its keymap) is what the compositor uses next.
fn type_vk(chunks: &[Chunk]) -> Result<()> {
    let conn = Connection::connect_to_env().context("no Wayland display")?;
    let (globals, mut queue) = registry_queue_init::<St>(&conn)?;
    let qh = queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=9, ()).context("no wl_seat")?;
    let manager: ZwpVirtualKeyboardManagerV1 =
        globals.bind(&qh, 1..=1, ()).context("compositor lacks zwp_virtual_keyboard_manager_v1")?;
    let kbd = manager.create_virtual_keyboard(&seat, &qh, ());
    let epoch = Instant::now();
    let t = || epoch.elapsed().as_millis() as u32;
    let result = (|| -> Result<()> {
        for chunk in chunks {
            let fd = memfd_create("vf-typemap", MemfdFlags::CLOEXEC)?;
            let mut file = std::fs::File::from(fd);
            file.write_all(chunk.keymap.as_bytes())?;
            file.write_all(&[0])?;
            kbd.keymap(1, std::os::fd::AsFd::as_fd(&file), chunk.keymap.len() as u32 + 1);
            queue.roundtrip(&mut St)?;
            kbd.modifiers(0, 0, 0, 0);
            for &code in &chunk.keys {
                kbd.key(t(), code, 1);
                queue.flush()?;
                std::thread::sleep(KEY_GAP);
                kbd.key(t(), code, 0);
                queue.flush()?;
                std::thread::sleep(KEY_GAP);
            }
            queue.roundtrip(&mut St)?;
        }
        Ok(())
    })();
    kbd.destroy();
    let _ = queue.roundtrip(&mut St);
    result
}

fn type_wtype(text: &str) -> Result<()> {
    let mut child = Command::new("wtype")
        .args(["-d", "2", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .context("could not run wtype")?;
    child.stdin.take().context("wtype stdin")?.write_all(text.as_bytes())?;
    let out = child.wait_with_output()?;
    if !out.status.success() {
        bail!("wtype failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

/// XTest: remaps one spare keycode to each character in turn (the xdotool technique), then restores it.
fn type_xtest(text: &str) -> Result<()> {
    let (conn, screen) = x11rb::connect(None).context("no X11 display")?;
    let root = conn.setup().roots[screen].root;
    conn.xtest_get_version(2, 2)?.reply().context("no XTEST extension")?;
    let (min, max) = (conn.setup().min_keycode, conn.setup().max_keycode);
    let map = conn.get_keyboard_mapping(min, max - min + 1)?.reply()?;
    let per = map.keysyms_per_keycode.max(1);
    let rows: Vec<&[u32]> = map.keysyms.chunks(per as usize).collect();
    let spare = rows.iter().rposition(|syms| syms.iter().all(|&s| s == 0)).unwrap_or(rows.len() - 1);
    let scratch = min + spare as u8;
    let original = rows[spare].to_vec();
    let result = (|| -> Result<()> {
        for sym in text.chars().filter_map(keysym) {
            conn.change_keyboard_mapping(1, scratch, per, &vec![sym; per as usize])?;
            conn.get_input_focus()?.reply()?;
            std::thread::sleep(KEY_GAP);
            conn.xtest_fake_input(KEY_PRESS_EVENT, scratch, 0, root, 0, 0, 0)?;
            conn.xtest_fake_input(KEY_RELEASE_EVENT, scratch, 0, root, 0, 0, 0)?;
            conn.get_input_focus()?.reply()?;
            std::thread::sleep(KEY_GAP);
        }
        Ok(())
    })();
    conn.change_keyboard_mapping(1, scratch, per, &original)?;
    conn.get_input_focus()?.reply()?;
    result
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for St {
    fn event(
        _: &mut St,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<St>,
    ) {
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for St {
    fn event(_: &mut St, _: &wl_seat::WlSeat, _: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<St>) {}
}

impl Dispatch<ZwpVirtualKeyboardManagerV1, ()> for St {
    fn event(
        _: &mut St,
        _: &ZwpVirtualKeyboardManagerV1,
        _: zwp_virtual_keyboard_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<St>,
    ) {
    }
}

impl Dispatch<ZwpVirtualKeyboardV1, ()> for St {
    fn event(
        _: &mut St,
        _: &ZwpVirtualKeyboardV1,
        _: zwp_virtual_keyboard_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<St>,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vf_core::{ClipboardMethod, Compositor, OverlayMethod};

    /// Replays a plan into the keysyms it would type.
    fn replay(chunks: &[Chunk]) -> Vec<u32> {
        chunks.iter().flat_map(|c| c.keys.iter().map(|&k| c.keysyms[k as usize - 1])).collect()
    }

    #[test]
    fn keymap_covers_every_char() {
        let chunks = plan("héllo 東京 ✓");
        assert_eq!(chunks.len(), 1);
        let golden = "xkb_keymap {
xkb_keycodes \"vf\" {
minimum = 8;
maximum = 255;
<K1> = 9;
<K2> = 10;
<K3> = 11;
<K4> = 12;
<K5> = 13;
<K6> = 14;
<K7> = 15;
<K8> = 16;
};
xkb_types \"vf\" { include \"complete\" };
xkb_compatibility \"vf\" { include \"complete\" };
xkb_symbols \"vf\" {
key <K1> { [ 0x68 ] };
key <K2> { [ 0xe9 ] };
key <K3> { [ 0x6c ] };
key <K4> { [ 0x6f ] };
key <K5> { [ 0x20 ] };
key <K6> { [ 0x1006771 ] };
key <K7> { [ 0x1004eac ] };
key <K8> { [ 0x1002713 ] };
};
};
";
        assert_eq!(chunks[0].keymap, golden);
        assert_eq!(chunks[0].keys, [1, 2, 3, 3, 4, 5, 6, 7, 5, 8]);
        let typed: Vec<u32> = "héllo 東京 ✓".chars().filter_map(keysym).collect();
        assert_eq!(replay(&chunks), typed);
    }

    #[test]
    fn chunks_large_alphabets() {
        let text: String = (0..150u32).map(|i| char::from_u32(0x4e00 + i).unwrap()).chain("一丁abc".chars()).collect();
        let chunks = plan(&text);
        assert_eq!(chunks.len(), 3);
        for c in &chunks {
            assert!(c.keysyms.len() <= MAX_KEYS);
            assert!(c.keys.iter().all(|&k| k >= 1 && k as usize <= c.keysyms.len()));
            assert_eq!(c.keymap.matches("key <K").count(), c.keysyms.len());
        }
        assert_eq!(chunks[0].keysyms.len(), 64);
        assert_eq!(chunks[1].keysyms.len(), 64);
        let typed: Vec<u32> = text.chars().filter_map(keysym).collect();
        assert_eq!(replay(&chunks), typed, "every char typed, in order");
        assert_eq!(plan("aaaa").len(), 1, "repeats reuse one slot");
        assert!(plan("").is_empty());
    }

    #[test]
    fn newline_maps_to_return_not_appended() {
        let with = plan("a\nb");
        assert_eq!(with[0].keysyms, [0x61, XK_RETURN, 0x62]);
        assert_eq!(with[0].keys, [1, 2, 3]);
        let without = plan("ab");
        assert!(!without[0].keysyms.contains(&XK_RETURN));
        assert_eq!(without[0].keys.len(), 2, "no Enter appended");
        assert!(!without[0].keymap.contains("0xff0d"));
        assert_eq!(keysym('\r'), None, "CR dropped; only the newline types Return");
    }

    fn caps(session: Session, inject: Vec<InjectMethod>) -> Capabilities {
        Capabilities {
            os: vf_core::Os::Linux,
            session,
            flatpak: false,
            hotkey: vec![],
            inject,
            clipboard: vec![ClipboardMethod::DataControl],
            overlay: OverlayMethod::LayerShell,
            tray: true,
            loopback: true,
        }
    }

    #[test]
    fn ladder_prefers_virtual_keyboard_then_wtype_then_xtest() {
        let wl = Session::Wayland { compositor: Compositor::Hyprland };
        let c = caps(wl.clone(), vec![InjectMethod::VirtualKeyboard, InjectMethod::Uinput]);
        assert_eq!(ladder(&c, true), [InjectMethod::VirtualKeyboard, InjectMethod::WtypeBin]);
        assert_eq!(ladder(&c, false), [InjectMethod::VirtualKeyboard]);
        let c = caps(Session::X11 { wm: None }, vec![InjectMethod::XTest]);
        assert_eq!(ladder(&c, true), [InjectMethod::XTest], "wtype is Wayland-only");
        let typer = LinuxTyper { methods: vec![] };
        assert!(typer.type_text("x").unwrap_err().to_string().contains("no typing method"));
    }
}
