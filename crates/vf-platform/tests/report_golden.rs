//! `report` golden output for faked sessions. `UPDATE_GOLDEN=1 cargo test -p vf-platform` rewrites the files.

use std::path::PathBuf;
use vf_core::{
    Capabilities, CheckState, ClipboardMethod, Compositor, HotkeyMethod, InjectMethod, Os, OverlayMethod, Session,
    Settings,
};
use vf_platform::report;

fn wayland(compositor: Compositor) -> Session {
    Session::Wayland { compositor }
}

fn caps(
    session: Session,
    hotkey: &[HotkeyMethod],
    inject: &[InjectMethod],
    clipboard: &[ClipboardMethod],
) -> Capabilities {
    Capabilities {
        os: Os::Linux,
        session,
        flatpak: false,
        hotkey: hotkey.to_vec(),
        inject: inject.to_vec(),
        clipboard: clipboard.to_vec(),
        overlay: OverlayMethod::LayerShell,
        tray: true,
        loopback: true,
    }
}

fn gnome() -> Capabilities {
    let mut c = caps(
        wayland(Compositor::Gnome),
        &[HotkeyMethod::Portal, HotkeyMethod::CompositorBind],
        &[],
        &[ClipboardMethod::X11],
    );
    c.overlay = OverlayMethod::None;
    c.tray = false;
    c
}

fn kde() -> Capabilities {
    caps(
        wayland(Compositor::Kde),
        &[HotkeyMethod::Portal, HotkeyMethod::CompositorBind],
        &[InjectMethod::Uinput],
        &[ClipboardMethod::DataControl, ClipboardMethod::X11],
    )
}

fn hyprland() -> Capabilities {
    caps(
        wayland(Compositor::Hyprland),
        &[HotkeyMethod::Portal, HotkeyMethod::CompositorBind],
        &[InjectMethod::VirtualKeyboard, InjectMethod::Uinput],
        &[ClipboardMethod::DataControl, ClipboardMethod::X11],
    )
}

fn sway() -> Capabilities {
    let mut c = caps(wayland(Compositor::Sway), &[HotkeyMethod::CompositorBind], &[], &[ClipboardMethod::DataControl]);
    c.loopback = false;
    c
}

fn x11() -> Capabilities {
    let mut c = caps(
        Session::X11 { wm: Some("i3".into()) },
        &[HotkeyMethod::X11, HotkeyMethod::CompositorBind],
        &[InjectMethod::XTest],
        &[ClipboardMethod::X11],
    );
    c.overlay = OverlayMethod::X11OverrideRedirect;
    c.tray = false;
    c
}

fn check(name: &str, caps: Capabilities) {
    let report = report(&caps, &Settings::default());
    for row in &report.rows {
        if row.state == CheckState::Missing {
            assert!(row.fix.is_some(), "{name}: missing row {} has no fix", row.capability);
        }
    }
    let actual = serde_json::to_string_pretty(&report).unwrap() + "\n";
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(format!("{name}.json"));
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &actual).unwrap();
    }
    // The goldens hold what an installed VoiceFlow says; tests run as a dev or test build.
    let me = vf_core::Profile::current();
    let actual = actual
        .replace(&format!("{}:", me.app_id), "io.github.infiniv.VoiceFlow:")
        .replace(&format!("{}:", me.name), "VoiceFlow:");
    let expected = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert_eq!(actual, expected, "{name}: report differs from {}", path.display());
}

#[test]
fn gnome_report() {
    check("gnome", gnome());
}

#[test]
fn kde_report() {
    check("kde", kde());
}

#[test]
fn hyprland_report() {
    check("hyprland", hyprland());
}

#[test]
fn sway_report() {
    check("sway", sway());
}

#[test]
fn x11_report() {
    check("x11", x11());
}

#[test]
fn forced_unavailable_method_is_missing_with_fix() {
    let mut settings = Settings::default();
    settings.hotkeys.method = vf_core::MethodPref::Force(HotkeyMethod::Evdev);
    let row = report(&hyprland(), &settings).rows.remove(0);
    assert_eq!(row.state, CheckState::Missing);
    assert!(row.fix.is_some());
}

#[test]
fn hyprland_hotkey_row_is_ok_once_the_binds_report_every_release() {
    use vf_platform::hypr_binds::{HoldBinds, KeyUp};
    let settings = Settings::default();
    let row = |hold| vf_platform::report_with_binds(&hyprland(), &settings, hold).rows.remove(0);
    let none = row(None);
    assert_eq!(none.state, CheckState::Degraded);
    assert!(none.fix.is_some(), "no bind found: the snippet is offered");
    assert_eq!(row(Some(HoldBinds::default())).state, CheckState::Degraded);
    for release in [KeyUp::Never, KeyUp::Sometimes] {
        let half = row(Some(HoldBinds { press: true, release }));
        assert_eq!(half.state, CheckState::Degraded, "{release:?}");
        let Some(vf_core::Fix::Snippet { text, .. }) = half.fix else { panic!("{release:?}: no replacement binds") };
        assert!(text.contains("ignore_mods = true"), "{text}");
    }
    let both = row(Some(HoldBinds { press: true, release: KeyUp::Always }));
    assert_eq!(both.state, CheckState::Ok, "{}", both.why);
    assert!(both.fix.is_none());
}
