#![allow(unused_variables, dead_code)] // W0 stub: U1.output removes this.
//! Clipboard, the paste-injector ladder and the focused app.

use vf_core::{AppId, Capabilities, Delivery, PasteChord, Result};

pub struct Output {}

impl Output {
    pub fn new(caps: &Capabilities) -> Output {
        todo!()
    }

    /// Sets CLIPBOARD and PRIMARY, waits for modifiers to be released, sends the paste chord through the first
    /// working injector, then restores the previous clipboard. Never sends Enter (R17).
    pub async fn deliver(&self, text: &str, app: Option<&AppId>, settings: &vf_core::Output) -> Result<Delivery> {
        todo!()
    }

    /// Puts `text` on the clipboard only.
    pub async fn copy(&self, text: &str) -> Result<()> {
        todo!()
    }
}

/// The paste chord for `app`: its override, else the setting, else the platform default for `Auto`.
pub fn resolve_chord(settings: &vf_core::Output, app: Option<&AppId>) -> PasteChord {
    todo!()
}

/// The focused window's app id (wlr-foreign-toplevel, X11 WM_CLASS, bundle id, exe name).
pub fn focused_app() -> Option<AppId> {
    todo!()
}
