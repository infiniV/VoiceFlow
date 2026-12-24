use serde::Serialize;
use std::collections::BTreeMap;
use vf_core::{Capabilities, ClipboardMethod, Compositor, HotkeyMethod, InjectMethod, Os, OverlayMethod, Session};

/// Wayland globals the probe records (research 04 §2.1 step 2).
pub const WAYLAND_GLOBALS: [&str; 7] = [
    "zwlr_layer_shell_v1",
    "ext_data_control_manager_v1",
    "zwlr_data_control_manager_v1",
    "zwp_virtual_keyboard_manager_v1",
    "xx_hotkey_manager_v1",
    "zwp_primary_selection_device_manager_v1",
    "zwlr_foreign_toplevel_manager_v1",
];

/// What the Linux probe observed, before any method is chosen.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Facts {
    pub session_type: Option<String>,
    pub wayland_display: bool,
    pub x11_display: bool,
    pub desktop: Option<String>,
    pub flatpak: bool,
    pub snap: bool,
    /// Interface name to advertised version, for the names in [`WAYLAND_GLOBALS`].
    pub wayland_globals: BTreeMap<String, u32>,
    pub portal: PortalFacts,
    pub sni_watcher: bool,
    pub sni_host: bool,
    pub uinput_writable: bool,
    /// Keyboard event devices, and how many of them this user can read.
    pub keyboards: u32,
    pub keyboards_readable: u32,
    pub pipewire: bool,
    pub pulse: bool,
    pub remote_desktop_token: bool,
    pub wtype_bin: bool,
    pub wl_copy_bin: bool,
}

/// Portal interface versions; `None` means the frontend does not expose the interface.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PortalFacts {
    pub running: bool,
    pub global_shortcuts: Option<u32>,
    pub remote_desktop: Option<u32>,
    pub remote_desktop_keyboard: bool,
    pub clipboard: Option<u32>,
    pub background: Option<u32>,
    pub host_registry: Option<u32>,
}

impl Facts {
    fn has(&self, global: &str) -> bool {
        self.wayland_globals.contains_key(global)
    }

    /// evdev hears the hotkey only if it can read every keyboard.
    fn evdev(&self) -> bool {
        self.keyboards > 0 && self.keyboards_readable == self.keyboards
    }

    fn session(&self) -> Session {
        let wayland = self.session_type.as_deref() == Some("wayland")
            || (self.session_type.as_deref() != Some("x11") && self.wayland_display);
        if wayland {
            Session::Wayland { compositor: compositor(self.desktop.as_deref().unwrap_or("")) }
        } else {
            Session::X11 { wm: self.desktop.clone().filter(|d| !d.is_empty()) }
        }
    }
}

fn compositor(desktop: &str) -> Compositor {
    let has = |name: &str| desktop.split(':').any(|d| d.eq_ignore_ascii_case(name));
    if has("GNOME") {
        Compositor::Gnome
    } else if has("KDE") {
        Compositor::Kde
    } else if has("Hyprland") {
        Compositor::Hyprland
    } else if has("sway") {
        Compositor::Sway
    } else if has("niri") {
        Compositor::Niri
    } else if has("COSMIC") {
        Compositor::Cosmic
    } else {
        Compositor::Other(desktop.to_string())
    }
}

/// Picks the usable methods, best first (research 04 §2.2). `layer_shell_built` is whether this binary can style a
/// layer surface.
pub fn capabilities(f: &Facts, layer_shell_built: bool) -> Capabilities {
    let session = f.session();
    let wayland = matches!(session, Session::Wayland { .. });
    let rd_keyboard = f.portal.remote_desktop.is_some() && f.portal.remote_desktop_keyboard;

    let mut hotkey = Vec::new();
    let mut inject = Vec::new();
    let mut clipboard = Vec::new();
    if wayland {
        if f.has("xx_hotkey_manager_v1") {
            hotkey.push(HotkeyMethod::XxHotkey);
        }
        if f.portal.global_shortcuts.is_some() {
            hotkey.push(HotkeyMethod::Portal);
        }
        if f.evdev() {
            hotkey.push(HotkeyMethod::Evdev);
        }
        hotkey.push(HotkeyMethod::CompositorBind);

        if rd_keyboard {
            inject.push(InjectMethod::RemoteDesktop);
        }
        if f.has("zwp_virtual_keyboard_manager_v1") {
            inject.push(InjectMethod::VirtualKeyboard);
        }
        if f.uinput_writable {
            inject.push(InjectMethod::Uinput);
        }
        if f.wtype_bin && f.has("zwp_virtual_keyboard_manager_v1") {
            inject.push(InjectMethod::WtypeBin);
        }

        if f.has("ext_data_control_manager_v1") || f.has("zwlr_data_control_manager_v1") {
            clipboard.push(ClipboardMethod::DataControl);
        }
        if rd_keyboard && f.portal.clipboard.is_some() {
            clipboard.push(ClipboardMethod::Portal);
        }
        if f.x11_display {
            clipboard.push(ClipboardMethod::X11);
        }
        if f.wl_copy_bin {
            clipboard.push(ClipboardMethod::WlCopyBin);
        }
    } else {
        if f.evdev() {
            hotkey.push(HotkeyMethod::Evdev);
        }
        hotkey.push(HotkeyMethod::X11);
        hotkey.push(HotkeyMethod::CompositorBind);
        inject.push(InjectMethod::XTest);
        if f.uinput_writable {
            inject.push(InjectMethod::Uinput);
        }
        clipboard.push(ClipboardMethod::X11);
    }

    let overlay = if wayland && layer_shell_built && f.has("zwlr_layer_shell_v1") {
        OverlayMethod::LayerShell
    } else if !wayland {
        OverlayMethod::X11OverrideRedirect
    } else {
        OverlayMethod::None
    };

    Capabilities {
        os: Os::Linux,
        session,
        flatpak: f.flatpak,
        hotkey,
        inject,
        clipboard,
        overlay,
        tray: f.sni_watcher && f.sni_host,
        loopback: f.pipewire || f.pulse,
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code, reason = "called only on macOS; kept compiled for tests"))]
pub(crate) fn macos(accessibility: bool) -> Capabilities {
    let (hotkey, inject) = if accessibility {
        (vec![HotkeyMethod::MacEventTap], vec![InjectMethod::MacCgEvent])
    } else {
        (vec![], vec![])
    };
    Capabilities {
        os: Os::MacOs,
        session: Session::MacOs,
        flatpak: false,
        hotkey,
        inject,
        clipboard: vec![ClipboardMethod::MacPasteboard],
        overlay: OverlayMethod::MacPanel,
        tray: true,
        loopback: true,
    }
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code, reason = "called only on Windows; kept compiled for tests"))]
pub(crate) fn windows() -> Capabilities {
    Capabilities {
        os: Os::Windows,
        session: Session::Windows,
        flatpak: false,
        hotkey: vec![HotkeyMethod::WinHook],
        inject: vec![InjectMethod::WinSendInput],
        clipboard: vec![ClipboardMethod::WinClipboard],
        overlay: OverlayMethod::WinTopmost,
        tray: true,
        loopback: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn this_machine() -> Facts {
        let globals = [
            ("zwlr_layer_shell_v1", 5),
            ("ext_data_control_manager_v1", 1),
            ("zwlr_data_control_manager_v1", 2),
            ("zwp_virtual_keyboard_manager_v1", 1),
            ("zwp_primary_selection_device_manager_v1", 1),
            ("zwlr_foreign_toplevel_manager_v1", 3),
        ];
        Facts {
            session_type: Some("wayland".into()),
            wayland_display: true,
            x11_display: true,
            desktop: Some("Hyprland".into()),
            wayland_globals: globals.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
            portal: PortalFacts { running: true, global_shortcuts: Some(1), ..Default::default() },
            sni_watcher: true,
            sni_host: true,
            uinput_writable: true,
            keyboards: 4,
            keyboards_readable: 1,
            pipewire: true,
            pulse: true,
            ..Default::default()
        }
    }

    #[test]
    fn hyprland_facts_pick_wlroots_methods() {
        let caps = capabilities(&this_machine(), true);
        assert_eq!(caps.session, Session::Wayland { compositor: Compositor::Hyprland });
        assert_eq!(caps.hotkey, [HotkeyMethod::Portal, HotkeyMethod::CompositorBind]);
        assert_eq!(caps.inject, [InjectMethod::VirtualKeyboard, InjectMethod::Uinput]);
        assert_eq!(caps.clipboard, [ClipboardMethod::DataControl, ClipboardMethod::X11]);
        assert_eq!(caps.overlay, OverlayMethod::LayerShell);
        assert!(caps.tray && caps.loopback);
    }

    #[test]
    fn evdev_needs_every_keyboard() {
        let mut f = this_machine();
        f.keyboards_readable = 4;
        assert!(capabilities(&f, true).hotkey.contains(&HotkeyMethod::Evdev));
        f.keyboards = 0;
        f.keyboards_readable = 0;
        assert!(!capabilities(&f, true).hotkey.contains(&HotkeyMethod::Evdev));
    }

    #[test]
    fn layer_shell_needs_the_feature() {
        assert_eq!(capabilities(&this_machine(), false).overlay, OverlayMethod::None);
    }

    #[test]
    fn remote_desktop_needs_keyboard_devices() {
        let mut f = this_machine();
        f.portal.remote_desktop = Some(2);
        assert!(!capabilities(&f, true).inject.contains(&InjectMethod::RemoteDesktop));
        f.portal.remote_desktop_keyboard = true;
        assert_eq!(capabilities(&f, true).inject[0], InjectMethod::RemoteDesktop);
    }

    #[test]
    fn desktop_names_map_to_compositors() {
        assert_eq!(compositor("ubuntu:GNOME"), Compositor::Gnome);
        assert_eq!(compositor("KDE"), Compositor::Kde);
        assert_eq!(compositor("sway"), Compositor::Sway);
        assert_eq!(compositor("labwc:wlroots"), Compositor::Other("labwc:wlroots".into()));
    }

    #[test]
    fn x11_session_uses_x11_methods() {
        let f = Facts {
            session_type: Some("x11".into()),
            x11_display: true,
            desktop: Some("i3".into()),
            ..Default::default()
        };
        let caps = capabilities(&f, true);
        assert_eq!(caps.session, Session::X11 { wm: Some("i3".into()) });
        assert_eq!(caps.hotkey, [HotkeyMethod::X11, HotkeyMethod::CompositorBind]);
        assert_eq!(caps.inject, [InjectMethod::XTest]);
        assert_eq!(caps.overlay, OverlayMethod::X11OverrideRedirect);
    }
}
