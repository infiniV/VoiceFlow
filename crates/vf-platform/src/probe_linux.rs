use crate::facts::{Facts, PortalFacts, WAYLAND_GLOBALS};
use gtk::gio;
use gtk::glib::Variant;
use gtk::glib::variant::ToVariant;
use std::collections::BTreeMap;
use std::env;
use std::ffi::CString;
use std::path::{Path, PathBuf};

const DBUS_TIMEOUT_MS: i32 = 200;
const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const SNI_WATCHER: &str = "org.kde.StatusNotifierWatcher";

/// Where the RemoteDesktop restore token is kept, relative to `$XDG_STATE_HOME` (research 04 §2.1 step 7).
pub const REMOTE_DESKTOP_TOKEN: &str = "voiceflow/remote-desktop.token";

pub fn facts() -> Facts {
    let var = |k: &str| env::var(k).ok().filter(|v| !v.is_empty());
    let runtime = var("XDG_RUNTIME_DIR").map(PathBuf::from);
    let wayland_display = var("WAYLAND_DISPLAY").is_some();

    let mut f = Facts {
        session_type: var("XDG_SESSION_TYPE"),
        wayland_display,
        x11_display: var("DISPLAY").is_some(),
        desktop: var("XDG_CURRENT_DESKTOP"),
        flatpak: Path::new("/.flatpak-info").exists(),
        snap: var("SNAP").is_some(),
        wayland_globals: if wayland_display { wayland_globals().unwrap_or_default() } else { BTreeMap::new() },
        uinput_writable: access("/dev/uinput", libc::W_OK),
        pipewire: runtime.as_ref().is_some_and(|r| r.join("pipewire-0").exists()),
        pulse: var("PULSE_SERVER").is_some() || runtime.as_ref().is_some_and(|r| r.join("pulse/native").exists()),
        remote_desktop_token: state_home().is_some_and(|s| s.join(REMOTE_DESKTOP_TOKEN).is_file()),
        wtype_bin: on_path("wtype"),
        wl_copy_bin: on_path("wl-copy"),
        ..Default::default()
    };
    (f.keyboards, f.keyboards_readable) = keyboards();
    match gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) {
        Ok(bus) => {
            f.portal = portal(&bus);
            f.sni_watcher = has_owner(&bus, SNI_WATCHER);
            f.sni_host = f.sni_watcher
                && property(&bus, SNI_WATCHER, "/StatusNotifierWatcher", SNI_WATCHER, "IsStatusNotifierHostRegistered")
                    .and_then(|v| v.get::<bool>())
                    .unwrap_or(false);
        }
        Err(e) => log::warn!("probe: no session bus: {e}"),
    }
    f
}

fn wayland_globals() -> Option<BTreeMap<String, u32>> {
    use wayland_client::protocol::wl_registry;
    use wayland_client::{Connection, Dispatch, QueueHandle};

    struct Globals(BTreeMap<String, u32>);
    impl Dispatch<wl_registry::WlRegistry, ()> for Globals {
        fn event(
            state: &mut Self,
            _: &wl_registry::WlRegistry,
            event: wl_registry::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let wl_registry::Event::Global { interface, version, .. } = event
                && WAYLAND_GLOBALS.contains(&interface.as_str())
            {
                state.0.insert(interface, version);
            }
        }
    }

    let conn = Connection::connect_to_env().map_err(|e| log::warn!("probe: wayland connect: {e}")).ok()?;
    let mut queue = conn.new_event_queue();
    let _registry = conn.display().get_registry(&queue.handle(), ());
    let mut globals = Globals(BTreeMap::new());
    queue.roundtrip(&mut globals).map_err(|e| log::warn!("probe: wayland roundtrip: {e}")).ok()?;
    Some(globals.0)
}

fn portal(bus: &gio::DBusConnection) -> PortalFacts {
    if !has_owner(bus, PORTAL) {
        return PortalFacts::default();
    }
    let version = |iface: &str| {
        property(bus, PORTAL, PORTAL_PATH, &format!("org.freedesktop.{iface}"), "version").and_then(|v| v.get::<u32>())
    };
    let remote_desktop = version("portal.RemoteDesktop");
    let remote_desktop_keyboard = remote_desktop.is_some()
        && property(bus, PORTAL, PORTAL_PATH, "org.freedesktop.portal.RemoteDesktop", "AvailableDeviceTypes")
            .and_then(|v| v.get::<u32>())
            .is_some_and(|t| t & 1 != 0);
    PortalFacts {
        running: true,
        global_shortcuts: version("portal.GlobalShortcuts"),
        remote_desktop,
        remote_desktop_keyboard,
        clipboard: version("portal.Clipboard"),
        background: version("portal.Background"),
        host_registry: version("host.portal.Registry"),
    }
}

fn call(
    bus: &gio::DBusConnection,
    dest: &str,
    path: &str,
    iface: &str,
    method: &str,
    args: Variant,
) -> Option<Variant> {
    bus.call_sync(
        Some(dest),
        path,
        iface,
        method,
        Some(&args),
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        DBUS_TIMEOUT_MS,
        gio::Cancellable::NONE,
    )
    .ok()
}

fn has_owner(bus: &gio::DBusConnection, name: &str) -> bool {
    call(
        bus,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameHasOwner",
        (name,).to_variant(),
    )
    .and_then(|v| v.get::<(bool,)>())
    .is_some_and(|(owned,)| owned)
}

fn property(bus: &gio::DBusConnection, dest: &str, path: &str, iface: &str, prop: &str) -> Option<Variant> {
    let reply = call(bus, dest, path, "org.freedesktop.DBus.Properties", "Get", (iface, prop).to_variant())?;
    reply.try_child_value(0)?.as_variant()
}

fn access(path: impl AsRef<Path>, mode: libc::c_int) -> bool {
    let Ok(c) = CString::new(path.as_ref().as_os_str().as_encoded_bytes()) else { return false };
    // SAFETY: `c` is a valid NUL-terminated path for the duration of the call.
    unsafe { libc::access(c.as_ptr(), mode) == 0 }
}

/// Keyboards under `/dev/input` (udev's test: the device has every key code 1..31) and how many this user can read.
fn keyboards() -> (u32, u32) {
    let Ok(dir) = std::fs::read_dir("/sys/class/input") else { return (0, 0) };
    let mut counts = (0, 0);
    for entry in dir.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|n| n.starts_with("event")) else { continue };
        let keys = std::fs::read_to_string(entry.path().join("device/capabilities/key")).unwrap_or_default();
        let low = keys.split_whitespace().last().and_then(|w| u64::from_str_radix(w, 16).ok()).unwrap_or(0);
        if low & 0xFFFF_FFFE == 0xFFFF_FFFE {
            counts.0 += 1;
            counts.1 += u32::from(access(Path::new("/dev/input").join(name), libc::R_OK));
        }
    }
    counts
}

fn state_home() -> Option<PathBuf> {
    env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
}

fn on_path(bin: &str) -> bool {
    env::var_os("PATH").is_some_and(|p| env::split_paths(&p).any(|d| access(d.join(bin), libc::X_OK)))
}
