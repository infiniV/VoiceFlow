use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum Os {
    Linux,
    MacOs,
    Windows,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum Session {
    X11 { wm: Option<String> },
    Wayland { compositor: Compositor },
    MacOs,
    Windows,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum Compositor {
    Gnome,
    Kde,
    Hyprland,
    Sway,
    Niri,
    Cosmic,
    Other(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
pub enum HotkeyMethod {
    /// The compositor gives the key out itself (`vicinae_hotkey_v1`, `xx_hotkey_v1`). Hyprland 0.56 and newer.
    WaylandHotkey,
    /// Documents from before 2.0 may name a protocol backend that never existed.
    #[serde(alias = "XxHotkey")]
    Portal,
    Evdev,
    X11,
    MacEventTap,
    WinHook,
    CompositorBind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
pub enum InjectMethod {
    VirtualKeyboard,
    Uinput,
    /// The desktop presses the keys, once the user has agreed (GNOME and KDE).
    RemoteDesktop,
    XTest,
    WtypeBin,
    /// Hyprland sends the keys to one window, whether or not it has the focus.
    HyprlandShortcut,
    MacCgEvent,
    WinSendInput,
    /// Test builds only (`e2e`): the text was appended to a file, nothing reached the desktop.
    FileSink,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
pub enum ClipboardMethod {
    DataControl,
    X11,
    MacPasteboard,
    WinClipboard,
    WlCopyBin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
pub enum OverlayMethod {
    LayerShell,
    X11OverrideRedirect,
    MacPanel,
    WinTopmost,
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Capabilities {
    pub os: Os,
    pub session: Session,
    pub flatpak: bool,
    /// Usable now, best first.
    pub hotkey: Vec<HotkeyMethod>,
    pub inject: Vec<InjectMethod>,
    pub clipboard: Vec<ClipboardMethod>,
    pub overlay: OverlayMethod,
    pub tray: bool,
    pub loopback: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum CheckState {
    Ok,
    Degraded,
    Missing,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct CheckRow {
    pub capability: String,
    pub method: Option<String>,
    pub state: CheckState,
    pub why: String,
    pub fix: Option<Fix>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub enum Fix {
    Snippet {
        label: String,
        text: String,
    },
    Command {
        label: String,
        cmd: String,
        needs_root: bool,
    },
    Link {
        label: String,
        url: String,
    },
    OpenSettings {
        label: String,
        pane: String,
    },
    /// A button. The desktop then asks the user whether VoiceFlow may paste.
    Allow {
        label: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct CapabilityReport {
    pub caps: Capabilities,
    pub rows: Vec<CheckRow>,
}
