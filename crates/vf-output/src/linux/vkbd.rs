use std::io::Write;
use std::sync::Mutex;
use std::time::Instant;

use anyhow::Context;
use rustix::fs::{MemfdFlags, memfd_create};
use vf_core::{InjectMethod, PasteChord, Result};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1;
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1;

use super::keys::{Key, chord_keys};
use crate::pipeline::Injector;

const MOD_SHIFT: u32 = 1;
const MOD_CTRL: u32 = 4;

/// Keymap holding only the paste-chord keys; evdev code = xkb code - 8.
const KEYMAP: &str = "xkb_keymap {
xkb_keycodes \"vf\" { minimum = 8; maximum = 255; <INS> = 9; <V> = 10; <LFSH> = 11; <LCTL> = 12; };
xkb_types \"vf\" { include \"complete\" };
xkb_compatibility \"vf\" { include \"complete\" };
xkb_symbols \"vf\" {
  key <INS> { [ Insert ] };
  key <V> { [ v, V ] };
  key <LFSH> { [ Shift_L ] };
  key <LCTL> { [ Control_L ] };
  modifier_map Shift { <LFSH> };
  modifier_map Control { <LCTL> };
};
};
";

fn code(key: Key) -> u32 {
    match key {
        Key::Insert => 1,
        Key::V => 2,
        Key::Shift => 3,
        Key::Ctrl => 4,
    }
}

/// In-process `zwp_virtual_keyboard_v1` with a keymap that holds only the paste chord.
pub(crate) struct VirtualKeyboard {
    conn: Mutex<Option<Vk>>,
    epoch: Instant,
}

struct Vk {
    queue: EventQueue<St>,
    kbd: ZwpVirtualKeyboardV1,
}

struct St;

impl VirtualKeyboard {
    pub fn new() -> VirtualKeyboard {
        VirtualKeyboard { conn: Mutex::new(None), epoch: Instant::now() }
    }

    fn open() -> Result<Vk> {
        let conn = Connection::connect_to_env().context("no Wayland display")?;
        let (globals, mut queue) = registry_queue_init::<St>(&conn)?;
        let qh = queue.handle();
        let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=9, ()).context("no wl_seat")?;
        let manager: ZwpVirtualKeyboardManagerV1 =
            globals.bind(&qh, 1..=1, ()).context("compositor lacks zwp_virtual_keyboard_manager_v1")?;
        let kbd = manager.create_virtual_keyboard(&seat, &qh, ());
        let fd = memfd_create("vf-keymap", MemfdFlags::CLOEXEC)?;
        let mut file = std::fs::File::from(fd);
        file.write_all(KEYMAP.as_bytes())?;
        file.write_all(&[0])?;
        kbd.keymap(1, std::os::fd::AsFd::as_fd(&file), KEYMAP.len() as u32 + 1);
        queue.roundtrip(&mut St)?;
        Ok(Vk { queue, kbd })
    }
}

impl Injector for VirtualKeyboard {
    fn method(&self) -> InjectMethod {
        InjectMethod::VirtualKeyboard
    }

    fn paste(&self, chord: PasteChord) -> Result<()> {
        let mut guard = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            *guard = Some(Self::open()?);
        }
        let vk = guard.as_mut().expect("opened");
        let (mods, key) = chord_keys(chord);
        let mask = mods.iter().fold(0, |m, k| {
            m | match k {
                Key::Shift => MOD_SHIFT,
                Key::Ctrl => MOD_CTRL,
                _ => 0,
            }
        });
        let t = || self.epoch.elapsed().as_millis() as u32;
        vk.kbd.modifiers(mask, 0, 0, 0);
        vk.kbd.key(t(), code(key), 1);
        vk.kbd.key(t(), code(key), 0);
        vk.kbd.modifiers(0, 0, 0, 0);
        if let Err(e) = vk.queue.roundtrip(&mut St) {
            *guard = None;
            return Err(e.into());
        }
        Ok(())
    }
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
        _: wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_manager_v1::Event,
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
        _: wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<St>,
    ) {
    }
}
