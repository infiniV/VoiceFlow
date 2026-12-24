//! What the system check says about pasting must be true: every way to paste it can name exists in this build. Here,
//! because the check (vf-platform) and the injectors (vf-output) do not know each other.
#![cfg(target_os = "linux")]

use vf_core::{CheckState, InjectMethod, Session, Settings};
use vf_platform::{Facts, PasteNow, PortalFacts, capabilities, paste_row, report};

const DESKTOPS: [&str; 9] = ["ubuntu:GNOME", "KDE", "Hyprland", "sway", "niri", "COSMIC", "labwc:wlroots", "XFCE", ""];

/// Every desktop, session type and package type, with and without each thing a method needs.
fn table() -> Vec<(String, Facts)> {
    let mut all = Vec::new();
    for desktop in DESKTOPS {
        for session in ["wayland", "x11"] {
            for package in ["deb", "rpm", "AppImage"] {
                for bits in 0..8 {
                    let bit = |n: u32| bits & (1 << n) != 0;
                    for devices in [None, Some(0), Some(2), Some(3), Some(7)] {
                        let mut f = Facts {
                            session_type: Some(session.into()),
                            wayland_display: session == "wayland",
                            x11_display: true,
                            desktop: Some(desktop.into()),
                            // The deb and rpm install the rule. It may still wait for a new login, and somebody with
                            // the AppImage may have run the command.
                            uinput_writable: bit(0),
                            wtype_bin: bit(1),
                            portal: PortalFacts { running: true, remote_desktop: devices, ..Default::default() },
                            ..Default::default()
                        };
                        if bit(2) && session == "wayland" {
                            f.wayland_globals.insert("zwp_virtual_keyboard_manager_v1".into(), 1);
                        }
                        all.push((format!("{desktop} {session} {package} {bits:03b} {devices:?}"), f));
                    }
                }
            }
        }
    }
    all
}

#[test]
fn every_way_to_paste_the_system_check_names_is_built() {
    for (name, facts) in table() {
        let caps = capabilities(&facts, true);
        for method in &caps.inject {
            assert!(vf_output::built(*method), "{name}: no injector for {method:?}");
        }
        for works in [true, false] {
            for rule in [true, false] {
                let row = paste_row(&caps, &PasteNow { works, rule });
                if row.state == CheckState::Ok {
                    assert!(works && !caps.inject.is_empty(), "{name}: OK, but nothing can paste");
                    assert_eq!(row.method, caps.inject.first().map(|m| format!("{m:?}")), "{name}");
                }
                assert!(row.state != CheckState::Missing || row.fix.is_some(), "{name}: nothing to do about it");
            }
        }
        // Before the app has asked anybody, a permission is not there.
        let row = report(&caps, &Settings::default()).rows.into_iter().find(|r| r.capability == "paste").unwrap();
        let only_asks = caps.inject == [InjectMethod::RemoteDesktop];
        assert_eq!(row.state == CheckState::Missing, only_asks || caps.inject.is_empty(), "{name}");
        assert_eq!(matches!(caps.session, Session::X11 { .. }), caps.inject == [InjectMethod::XTest], "{name}");
    }
}

#[test]
fn what_is_not_built_is_not_claimed() {
    for method in [InjectMethod::FileSink, InjectMethod::HyprlandShortcut, InjectMethod::MacCgEvent] {
        assert!(!vf_output::built(method), "{method:?}");
    }
}
