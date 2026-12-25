//! `report` golden output for faked sessions. `UPDATE_GOLDEN=1 cargo test -p vf-platform` rewrites the files.

use std::path::PathBuf;
use vf_core::{
    Capabilities, CheckState, ClipboardMethod, Compositor, Fix, HotkeyMethod, InjectMethod, Os, OverlayMethod, Session,
    Settings,
};
use vf_input::{Reach, Route};
use vf_platform::hypr_binds::{HoldBinds, KeyUp};
use vf_platform::{Live, PasteNow, paste_row, report, report_live};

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

/// 0.55 and older: no hotkey protocol.
fn hyprland() -> Capabilities {
    caps(
        wayland(Compositor::Hyprland),
        &[HotkeyMethod::Portal, HotkeyMethod::CompositorBind],
        &[InjectMethod::VirtualKeyboard, InjectMethod::Uinput],
        &[ClipboardMethod::DataControl, ClipboardMethod::X11],
    )
}

fn hyprland_056() -> Capabilities {
    Capabilities {
        hotkey: vec![HotkeyMethod::WaylandHotkey, HotkeyMethod::Portal, HotkeyMethod::CompositorBind],
        ..hyprland()
    }
}

fn answered(route: Route, binds: Option<HoldBinds>) -> Live {
    let reach = Reach { method: Some(HotkeyMethod::WaylandHotkey), route: Some(route), ..Reach::default() };
    Live { binds, reach, paste: None }
}

fn sway() -> Capabilities {
    let mut c = caps(wayland(Compositor::Sway), &[HotkeyMethod::CompositorBind], &[], &[ClipboardMethod::DataControl]);
    c.loopback = false;
    c
}

fn niri() -> Capabilities {
    caps(wayland(Compositor::Niri), &[HotkeyMethod::CompositorBind], &[], &[ClipboardMethod::DataControl])
}

fn x11() -> Capabilities {
    let mut c = caps(
        Session::X11 { wm: Some("i3".into()) },
        &[HotkeyMethod::X11, HotkeyMethod::CompositorBind],
        &[InjectMethod::XTest],
        &[ClipboardMethod::X11],
    );
    c.overlay = OverlayMethod::None;
    c.tray = false;
    c
}

fn check(name: &str, caps: Capabilities) {
    check_live(name, caps, Live::default());
}

fn check_live(name: &str, caps: Capabilities, live: Live) {
    let report = report_live(&caps, &Settings::default(), &live);
    for row in &report.rows {
        if row.state == CheckState::Missing {
            assert!(row.fix.is_some(), "{name}: missing row {} has no fix", row.capability);
        }
    }
    let actual = serde_json::to_string_pretty(&report).unwrap() + "\n";
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(format!("{name}.json"));
    // The goldens hold what an installed VoiceFlow says; tests run as a dev or test build.
    let me = vf_core::Profile::current();
    let actual = actual
        .replace(&format!("{}:", me.app_id), "io.github.infiniv.VoiceFlow:")
        .replace(&format!("{}:", me.name), "VoiceFlow:");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &actual).unwrap();
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert_eq!(actual, expected, "{name}: report differs from {}", path.display());
}

#[test]
fn gnome_report() {
    check("gnome", gnome());
}

/// From the AppImage, before the user has agreed.
#[test]
fn gnome_asks_report() {
    check("gnome-asks", Capabilities { inject: vec![InjectMethod::RemoteDesktop], ..gnome() });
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
fn hyprland_056_report() {
    check_live("hyprland-0.56", hyprland_056(), answered(Route::Direct, None));
}

#[test]
fn hyprland_056_refused_report() {
    check_live("hyprland-0.56-refused", hyprland_056(), answered(Route::Taken, None));
}

#[test]
fn hyprland_057_report() {
    check_live("hyprland-0.57", hyprland_056(), answered(Route::NotOffered, None));
}

#[test]
fn sway_report() {
    check("sway", sway());
}

#[test]
fn niri_report() {
    check("niri", niri());
}

/// niri binds a chord to a key that is not a modifier. It once got the line `Ctrl+Super_L`, which does nothing there.
#[test]
fn niri_gets_a_line_only_for_a_key_it_can_bind() {
    let mut settings = Settings::default();
    let row = report(&niri(), &settings).rows.remove(0);
    assert_eq!((row.state, row.fix.is_none()), (CheckState::Degraded, true));
    assert!(row.why.starts_with("niri can't use Ctrl+Super."), "{}", row.why);
    settings.hotkeys.hold = Some("Super+F9".parse().unwrap());
    let fix = report(&niri(), &settings).rows.remove(0).fix;
    assert!(matches!(&fix, Some(Fix::Snippet { text, .. }) if text.starts_with("Super+F9 {")), "{fix:?}");
}

#[test]
fn x11_report() {
    check("x11", x11());
}

/// GNOME and KDE in every state of pasting: the user reads what works, or the one thing to do.
#[test]
fn paste_row_says_what_to_do() {
    use InjectMethod::{RemoteDesktop, Uinput};
    let mut said = Vec::new();
    for (desktop, base) in [("GNOME", gnome()), ("KDE", kde())] {
        for (inject, works, rule) in [
            (vec![Uinput, RemoteDesktop], true, true),
            (vec![RemoteDesktop], true, false),
            (vec![RemoteDesktop], false, false),
            (vec![Uinput, RemoteDesktop], false, true),
            (vec![Uinput], false, true),
            (vec![], false, true),
            (vec![], false, false),
        ] {
            let caps = Capabilities { inject: inject.clone(), ..base.clone() };
            let row = paste_row(&caps, &PasteNow { works, rule });
            assert_eq!(row.state == CheckState::Ok, works, "{desktop} {inject:?}: {}", row.why);
            assert_eq!(row.why.starts_with("Works"), works, "{desktop} {inject:?}: {}", row.why);
            assert_eq!(row.state == CheckState::Missing, row.fix.is_some(), "{desktop} {inject:?}");
            assert!(works || row.why.contains("copies the text"), "{}", row.why);
            let to_do = row.fix.map(|f| match f {
                Fix::Allow { label } | Fix::Command { label, .. } => label,
                other => panic!("{other:?}"),
            });
            said.push(format!("{desktop} {inject:?} works={works} rule={rule}\n  {}\n  {to_do:?}\n", row.why));
        }
    }
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/paste.txt");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, said.concat()).unwrap();
    }
    assert_eq!(said.concat(), std::fs::read_to_string(&path).unwrap());
}

/// The command is shown to be pasted into a shell as root, so it says exactly what the packaged rule says.
#[test]
fn the_command_installs_the_packaged_rule() {
    let row = paste_row(&sway(), &PasteNow { works: false, rule: false });
    let Some(Fix::Command { cmd, needs_root: true, .. }) = row.fix else { panic!("{row:?}") };
    let packaged = include_str!("../../../packaging/linux/70-voiceflow-uinput.rules");
    assert!(cmd.starts_with(&format!("echo '{}' | sudo tee /etc/", packaged.lines().last().unwrap())), "{cmd}");
}

#[test]
fn macos_report() {
    check("macos", vf_platform::macos(true));
    check("macos-blocked", vf_platform::macos(false));
}

#[test]
fn windows_report() {
    check("windows", vf_platform::windows());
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
    let settings = Settings::default();
    let row = |hold| report_live(&hyprland(), &settings, &Live { binds: hold, ..Live::default() }).rows.remove(0);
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

#[test]
fn hyprland_asks_for_nothing_whenever_the_key_already_works() {
    let row = |live: Live| report_live(&hyprland_056(), &Settings::default(), &live).rows.remove(0);
    let lines = |release| Some(HoldBinds { press: true, release });
    let says = |live: Live| {
        let r = row(live);
        (r.state, r.fix.is_some(), r.why)
    };
    use CheckState::{Degraded, Ok};

    let (state, fix, why) = says(answered(Route::Taken, lines(KeyUp::Always)));
    assert_eq!((state, fix), (Ok, false), "lines that report everything keep working: {why}");
    assert!(why.contains("delete"), "{why}");
    let (state, fix, why) = says(answered(Route::Taken, lines(KeyUp::Sometimes)));
    assert_eq!((state, fix), (Degraded, false), "deleting is better than replacing: {why}");
    assert!(why.contains("Delete the VoiceFlow lines"), "{why}");

    let (state, fix, why) = says(answered(Route::NotOffered, lines(KeyUp::Always)));
    assert_eq!((state, fix), (Ok, false), "{why}");
    assert!(!why.contains("delete"), "0.57 needs the lines: {why}");
    assert_eq!(says(answered(Route::NotOffered, lines(KeyUp::Sometimes))).0, Degraded);

    let mut heard = answered(Route::NotOffered, None);
    heard.reach.line_heard = true;
    assert_eq!(says(heard).0, Ok, "a line without our description still works");
    let mut fell_back = answered(Route::Direct, None);
    fell_back.reach.method = Some(HotkeyMethod::Portal);
    assert!(says(fell_back).1, "the row is about the method that runs");
}

#[test]
fn a_key_the_portal_can_be_asked_for_or_already_gave_is_ok() {
    let mut settings = Settings::default();
    let given = Live { reach: Reach { given: Some("Ctrl+Super".into()), ..Reach::default() }, ..Live::default() };
    assert_eq!(report_live(&kde(), &settings, &given).rows[0].state, CheckState::Ok);
    settings.hotkeys.hold = Some("F9".parse().unwrap());
    for caps in [kde(), gnome()] {
        assert_eq!(report(&caps, &settings).rows[0].state, CheckState::Ok);
    }
}
