#![allow(unused_variables, dead_code)] // W0 stub: U1.input removes this.
//! Global hotkeys behind one `start`: handy-keys, the GlobalShortcuts portal, X11 XInput2, plus
//! compositor bind snippets and the stuck-key watchdog.

use std::path::Path;
use vf_core::{Capabilities, Compositor, HotkeyMethod, Hotkeys, MethodPref, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    Hold,
    Toggle,
    FixLast,
    PasteLast,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyEvent {
    Pressed(Action),
    Released(Action),
}

/// Keeps the backend alive; dropping it unregisters every binding.
pub struct HotkeyHandle {}

impl HotkeyHandle {
    pub fn method(&self) -> HotkeyMethod {
        todo!()
    }

    /// Re-registers with new bindings on the same backend.
    pub async fn update(&self, bindings: &Hotkeys) -> Result<()> {
        todo!()
    }
}

/// Picks the first usable backend from `caps.hotkey` (or the forced one) and registers `bindings`.
pub async fn start(
    caps: &Capabilities,
    pref: &MethodPref<HotkeyMethod>,
    bindings: &Hotkeys,
    tx: tokio::sync::mpsc::Sender<HotkeyEvent>,
) -> Result<HotkeyHandle> {
    todo!()
}

/// Bind lines that run `exe ptt start|stop|toggle` for compositors without a usable portal.
pub fn compositor_snippet(compositor: &Compositor, bindings: &Hotkeys, exe: &Path) -> Option<String> {
    todo!()
}
