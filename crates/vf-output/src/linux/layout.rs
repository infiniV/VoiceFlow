//! Which key positions make the paste chord here. A virtual keyboard sends positions, and the desktop turns them into
//! characters with the user's own keymap. So the positions are looked up in that keymap: V is where `v` is on Dvorak,
//! and Ctrl is the key that acts as Ctrl after a remap. A position that cannot be known is never pressed, because it
//! would be another shortcut.

use std::ffi::{CString, c_char, c_int};
use std::os::fd::OwnedFd;
use std::os::unix::fs::FileExt;
use std::ptr::NonNull;

use anyhow::{Context, bail, ensure};
use vf_core::Result;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_keyboard, wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};

use super::keys::Key;

/// evdev code = xkb code - 8.
const EVDEV: u32 = 8;
/// Where V is on a US keyboard. Apps look here when no layout of the user has a `v`.
const US_V: u16 = 47;

/// evdev codes of the keys an injector may press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Codes {
    ctrl: u16,
    shift: u16,
    v: u16,
    insert: u16,
}

impl Codes {
    pub fn of(&self, key: Key) -> u16 {
        match key {
            Key::Ctrl => self.ctrl,
            Key::Shift => self.shift,
            Key::V => self.v,
            Key::Insert => self.insert,
        }
    }

    pub fn all(&self) -> [u16; 4] {
        [self.ctrl, self.shift, self.v, self.insert]
    }

    #[cfg(test)]
    pub const US: Codes = Codes { ctrl: 29, shift: 42, v: US_V, insert: 110 };

    #[cfg(test)]
    pub fn with_v(self, v: u16) -> Codes {
        Codes { v, ..self }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Found {
    Codes(Codes),
    /// The user switches between layouts that have V in different places, and the keymap does not say which is on.
    Depends,
}

/// Finds the codes now: the user may have changed the layout since the last paste.
pub(crate) type Look = std::sync::Arc<dyn Fn() -> Result<Found> + Send + Sync>;

#[allow(non_camel_case_types, reason = "the names libxkbcommon uses")]
mod ffi {
    use super::{c_char, c_int};

    #[repr(C)]
    pub struct xkb_context {
        _p: [u8; 0],
    }
    #[repr(C)]
    pub struct xkb_keymap {
        _p: [u8; 0],
    }
    #[cfg(test)]
    #[repr(C)]
    pub struct xkb_rule_names {
        pub rules: *const c_char,
        pub model: *const c_char,
        pub layout: *const c_char,
        pub variant: *const c_char,
        pub options: *const c_char,
    }

    // GTK links this library too, so it is on every system the app runs on.
    #[link(name = "xkbcommon")]
    unsafe extern "C" {
        pub fn xkb_context_new(flags: c_int) -> *mut xkb_context;
        pub fn xkb_context_unref(context: *mut xkb_context);
        pub fn xkb_keymap_new_from_string(
            context: *mut xkb_context,
            string: *const c_char,
            format: c_int,
            flags: c_int,
        ) -> *mut xkb_keymap;
        #[cfg(test)]
        pub fn xkb_keymap_new_from_names(
            context: *mut xkb_context,
            names: *const xkb_rule_names,
            flags: c_int,
        ) -> *mut xkb_keymap;
        pub fn xkb_keymap_unref(keymap: *mut xkb_keymap);
        pub fn xkb_keymap_min_keycode(keymap: *mut xkb_keymap) -> u32;
        pub fn xkb_keymap_max_keycode(keymap: *mut xkb_keymap) -> u32;
        pub fn xkb_keymap_num_layouts(keymap: *mut xkb_keymap) -> u32;
        pub fn xkb_keymap_key_get_syms_by_level(
            keymap: *mut xkb_keymap,
            key: u32,
            layout: u32,
            level: u32,
            syms_out: *mut *const u32,
        ) -> c_int;
    }
}

struct Keymap(NonNull<ffi::xkb_keymap>);

impl Drop for Keymap {
    fn drop(&mut self) {
        // SAFETY: we hold the one reference `compile` got.
        unsafe { ffi::xkb_keymap_unref(self.0.as_ptr()) }
    }
}

impl Keymap {
    fn parse(text: &[u8]) -> Result<Keymap> {
        let end = text.iter().position(|&b| b == 0).unwrap_or(text.len());
        let text = CString::new(&text[..end])?;
        // SAFETY: `text` is a C string that outlives the call; 1 is the text format.
        Keymap::compile(|context| unsafe { ffi::xkb_keymap_new_from_string(context, text.as_ptr(), 1, 0) })
    }

    fn compile(make: impl FnOnce(*mut ffi::xkb_context) -> *mut ffi::xkb_keymap) -> Result<Keymap> {
        // SAFETY: no preconditions. The keymap keeps its own reference to the context.
        unsafe {
            let context = ffi::xkb_context_new(0);
            ensure!(!context.is_null(), "no xkb context");
            let keymap = make(context);
            ffi::xkb_context_unref(context);
            NonNull::new(keymap).map(Keymap).context("the keymap does not compile")
        }
    }

    /// Whether `key` gives `sym` in `layout` with no modifier held.
    fn gives(&self, key: u32, layout: u32, sym: u32) -> bool {
        let mut syms = std::ptr::null();
        // SAFETY: the keymap is alive, and `syms` then points at `n` symbols it owns.
        unsafe {
            let n = ffi::xkb_keymap_key_get_syms_by_level(self.0.as_ptr(), key, layout, 0, &mut syms);
            n > 0 && std::slice::from_raw_parts(syms, n as usize).contains(&sym)
        }
    }

    /// The key that gives `sym` in `layout`: `usual` if it does, else the first.
    fn find(&self, layout: u32, sym: u32, usual: u16) -> Option<u16> {
        // SAFETY: the keymap is alive.
        let (min, max) =
            unsafe { (ffi::xkb_keymap_min_keycode(self.0.as_ptr()), ffi::xkb_keymap_max_keycode(self.0.as_ptr())) };
        // uinput has no codes above this one that are keys of a keyboard.
        let max = max.min(EVDEV + 255);
        std::iter::once(u32::from(usual) + EVDEV)
            .chain(min.max(EVDEV + 1)..=max)
            .find(|&key| self.gives(key, layout, sym))
            .and_then(|key| u16::try_from(key - EVDEV).ok())
    }

    /// The codes in the layout `active`, or in every layout if they agree.
    fn codes(&self, active: Option<u32>) -> Result<Found> {
        const V: u32 = 0x76;
        const INSERT: u32 = 0xff63;
        const SHIFT: [u32; 2] = [0xffe1, 0xffe2];
        const CTRL: [u32; 2] = [0xffe3, 0xffe4];
        // SAFETY: the keymap is alive.
        let layouts = unsafe { ffi::xkb_keymap_num_layouts(self.0.as_ptr()) };
        ensure!(layouts > 0, "the keymap has no layout");
        let modifier = |syms: [u32; 2], usual: u16| syms.iter().find_map(|&sym| self.find(0, sym, usual));
        let at: Vec<Option<u16>> = (0..layouts).map(|l| self.find(l, V, US_V)).collect();
        // Under a layout without Latin letters, apps read shortcuts through one that has them.
        let latin = at.iter().flatten().next().copied().unwrap_or(US_V);
        let v = match active.and_then(|l| at.get(l as usize)) {
            Some(v) => v.unwrap_or(latin),
            None if at.iter().flatten().all(|&v| v == latin) => latin,
            None => return Ok(Found::Depends),
        };
        Ok(Found::Codes(Codes {
            ctrl: modifier(CTRL, 29).context("no key is Ctrl")?,
            shift: modifier(SHIFT, 42).context("no key is Shift")?,
            v,
            insert: self.find(0, INSERT, 110).context("no key is Insert")?,
        }))
    }
}

/// Looks the codes up in the keymap the compositor gives every program. `active` is asked for the number of the layout
/// that is on, only when it matters.
pub(crate) fn here(active: impl FnOnce() -> Option<u32>) -> Result<Found> {
    let keymap = Keymap::parse(&keymap_text(&Connection::connect_to_env().context("no Wayland display")?)?)?;
    match keymap.codes(None)? {
        Found::Depends => match active() {
            Some(layout) => keymap.codes(Some(layout)),
            None => Ok(Found::Depends),
        },
        found => Ok(found),
    }
}

#[derive(Default)]
struct St {
    has_keyboard: bool,
    keymap: Option<(OwnedFd, u32)>,
}

fn keymap_text(conn: &Connection) -> Result<Vec<u8>> {
    let (globals, mut queue) = registry_queue_init::<St>(conn)?;
    let qh = queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=7, ()).context("no wl_seat")?;
    let mut st = St::default();
    queue.roundtrip(&mut st)?;
    // Asking a seat without one for its keyboard is a protocol error.
    ensure!(st.has_keyboard, "the seat has no keyboard");
    seat.get_keyboard(&qh, ());
    queue.roundtrip(&mut st)?;
    let Some((fd, size)) = st.keymap else { bail!("the compositor sent no keymap") };
    let mut text = vec![0; size as usize];
    std::fs::File::from(fd).read_exact_at(&mut text, 0).context("reading the keymap")?;
    Ok(text)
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
    fn event(st: &mut St, _: &wl_seat::WlSeat, event: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<St>) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(c) } = event {
            st.has_keyboard = c.contains(wl_seat::Capability::Keyboard);
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for St {
    fn event(
        st: &mut St,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<St>,
    ) {
        if let wl_keyboard::Event::Keymap { format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1), fd, size } = event {
            st.keymap = Some((fd, size));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A keymap as the desktop would build it from the user's settings.
    fn keymap(layout: &str, variant: &str, options: &str) -> Keymap {
        let c = |s: &str| CString::new(s).unwrap();
        let (rules, model, layout, variant, options) = (c("evdev"), c("pc105"), c(layout), c(variant), c(options));
        let names = ffi::xkb_rule_names {
            rules: rules.as_ptr(),
            model: model.as_ptr(),
            layout: layout.as_ptr(),
            variant: variant.as_ptr(),
            options: options.as_ptr(),
        };
        // SAFETY: every name outlives the call.
        Keymap::compile(|context| unsafe { ffi::xkb_keymap_new_from_names(context, &names, 0) }).unwrap()
    }

    fn codes(layout: &str, variant: &str, options: &str) -> Codes {
        match keymap(layout, variant, options).codes(None).unwrap() {
            Found::Codes(c) => c,
            Found::Depends => panic!("{layout} {variant}: which layout is on?"),
        }
    }

    #[test]
    fn v_is_found_where_the_layout_has_it() {
        assert_eq!(codes("us", "", ""), Codes::US);
        assert_eq!(codes("fr", "", ""), Codes::US, "AZERTY has V where QWERTY does");
        assert_eq!(codes("de", "", ""), Codes::US);
        assert_eq!(codes("us", "dvorak", "").v, 52, "the key a US keyboard prints a full stop on");
        assert_eq!(codes("us", "colemak", "").v, US_V);
        assert_ne!(codes("fr", "bepo", "").v, US_V);
    }

    #[test]
    fn ctrl_is_the_key_that_acts_as_ctrl() {
        assert_eq!(codes("us", "", "ctrl:nocaps").ctrl, 29, "both do, so the usual one");
        let swapped = codes("us", "", "ctrl:swapcaps");
        assert_eq!((swapped.ctrl, swapped.v), (58, US_V), "Caps Lock is Ctrl, and Ctrl is Caps Lock");
        assert_eq!(codes("us", "", "ctrl:swap_lalt_lctl").ctrl, 56);
    }

    #[test]
    fn a_layout_without_latin_letters_uses_the_one_that_has_them() {
        assert_eq!(codes("ru", "", "").v, US_V);
        assert_eq!(codes("us,ru", "", "").v, US_V);
        assert_eq!(codes("us,ru", "dvorak,", "").v, 52);
    }

    #[test]
    fn layouts_that_disagree_need_the_one_that_is_on() {
        let both = keymap("us,us", ",dvorak", "");
        assert_eq!(both.codes(None).unwrap(), Found::Depends);
        for (on, v) in [(0, US_V), (1, 52)] {
            let Found::Codes(c) = both.codes(Some(on)).unwrap() else { panic!("layout {on} is known") };
            assert_eq!(c.v, v);
        }
        assert_eq!(both.codes(Some(7)).unwrap(), Found::Depends, "there is no such layout");
    }

    #[test]
    fn a_keymap_that_is_none_is_refused() {
        assert!(Keymap::parse(b"not a keymap\0").is_err());
    }

    /// The whole way: a compositor hands the keymap over, as GNOME and KDE do to a program without a window.
    #[test]
    fn the_keymap_comes_from_the_compositor() {
        let text = br#"xkb_keymap {
            xkb_keycodes { minimum = 8; maximum = 255; <INS> = 118; <V> = 60; <LFSH> = 50; <LCTL> = 66; };
            xkb_types { type "ONE_LEVEL" { modifiers = none; map[none] = Level1; level_name[Level1] = "Any"; }; };
            xkb_compatibility { };
            xkb_symbols { key <INS> { [ Insert ] }; key <V> { [ v ] }; key <LFSH> { [ Shift_L ] }; key <LCTL> { [ Control_L ] }; };
        };"#;
        let compositor = crate::linux::compositor::Compositor::with_keymap(text);
        let conn = Connection::from_socket(compositor.connect()).unwrap();
        let keymap = Keymap::parse(&keymap_text(&conn).unwrap()).unwrap();
        assert_eq!(keymap.codes(None).unwrap(), Found::Codes(Codes { ctrl: 58, shift: 42, v: 52, insert: 110 }));
    }

    #[test]
    fn a_seat_without_a_keyboard_is_no_crash() {
        let compositor = crate::linux::compositor::Compositor::start(Default::default());
        let conn = Connection::from_socket(compositor.connect()).unwrap();
        assert!(keymap_text(&conn).is_err());
    }
}
