//! What is known about how the hold key gets here, for the page that tells the user.

use vf_core::{Chord, HotkeyMethod, Key, NamedKey};

/// How the compositor answered when asked for a chord.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// It sends the key's press and release.
    Direct,
    /// Something else already has the chord, on Hyprland a line in the user's settings file.
    Taken,
    /// It doesn't hand out this chord, or only says that it was tapped.
    NotOffered,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reach {
    /// The backend that is running. `None` before one has started.
    pub method: Option<HotkeyMethod>,
    /// What the hotkey protocol said about the hold key.
    pub route: Option<Route>,
    /// The hold key arrived through a line in the desktop's own settings file.
    pub line_heard: bool,
    /// The key the desktop's portal says it gave us for holding.
    pub given: Option<String>,
}

/// True for a chord that Hyprland 0.57 and newer only report as a tap: one that ends in a modifier key.
pub fn only_a_tap(chord: &Chord) -> bool {
    use NamedKey::{CapsLock, RightAlt, RightCtrl, ScrollLock};
    matches!(chord.key(), None | Some(Key::Named(RightCtrl | RightAlt | ScrollLock | CapsLock)))
}

/// Whether the desktop portal can be asked for this chord. Its text form needs a key that is not a modifier.
pub fn portal_can_ask_for(chord: &Chord) -> bool {
    chord.key().is_some() && !chord.0.contains(&Key::Fn)
}
