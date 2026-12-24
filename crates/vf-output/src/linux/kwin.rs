//! KDE tells no program which window is in front, but it runs small scripts that any program of the user hands it. Ours
//! reports the window whenever another one comes to the front, so a question about it costs nothing.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::{Context, ensure};
use futures_util::StreamExt;
use vf_core::{AppId, Result};
use zbus::message::Header;
use zbus::names::BusName;
use zbus::{Connection, fdo};

use super::bus::{self, Bus};
use crate::Window;
use crate::pipeline::Desktop;

const KWIN: &str = "org.kde.KWin";
const SCRIPTING: &str = "org.kde.kwin.Scripting";
const PATH: &str = "/Focus";

/// Plasma 6 and Plasma 5 have different names for the same things. `ME` is our address on the bus.
const SCRIPT: &str = r#"// VoiceFlow asks which window is in front, so that it pastes into the one you spoke to.
function report(w) {
    var id = w ? String(w.internalId) : "";
    var app = w ? String(w.desktopFileName || w.resourceClass || "") : "";
    callDBus("ME", "/Focus", "voiceflow.Focus", "Active", id, app);
}
var changed = workspace.windowActivated || workspace.clientActivated;
changed.connect(report);
report(workspace.activeWindow || workspace.activeClient);
"#;

#[derive(Default)]
struct Front {
    /// The address of KWin: nobody else is believed.
    kwin: Option<String>,
    window: Option<Window>,
}

type Shared = Arc<Mutex<Front>>;

fn lock(front: &Shared) -> MutexGuard<'_, Front> {
    front.lock().unwrap_or_else(|e| e.into_inner())
}

struct Focus(Shared);

#[zbus::interface(name = "voiceflow.Focus")]
impl Focus {
    fn active(&self, id: &str, app: &str, #[zbus(header)] header: Header<'_>) {
        let mut front = lock(&self.0);
        if front.kwin.is_some() && header.sender().map(|s| s.as_str()) == front.kwin.as_deref() {
            front.window = window(id, app);
        }
    }
}

fn window(id: &str, app: &str) -> Option<Window> {
    // Some programs give the path of their menu entry.
    let app = app.rsplit('/').next().unwrap_or(app);
    let app = app.strip_suffix(".desktop").unwrap_or(app);
    let app = (!app.is_empty()).then(|| AppId(app.into()));
    (!id.is_empty()).then(|| Window { id: id.into(), app, pid: None })
}

/// Follows the window in front until it is dropped.
pub(crate) struct Kwin {
    front: Shared,
    _stop: tokio::sync::oneshot::Sender<()>,
}

impl Kwin {
    pub fn start(bus: Bus) -> Kwin {
        let front = Shared::default();
        let (_stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let watch = front.clone();
        bus::spawn(async move {
            tokio::select! {
                r = follow(bus, watch) => log::warn!("which window is in front is not known: {:#}", r.unwrap_err()),
                _ = stopped => {}
            }
        });
        Kwin { front, _stop }
    }
}

async fn follow(bus: Bus, front: Shared) -> Result<std::convert::Infallible> {
    let conn = bus.connect().await?;
    conn.object_server().at(PATH, Focus(front.clone())).await?;
    let mut owners = fdo::DBusProxy::new(&conn).await?.receive_name_owner_changed_with_args(&[(0, KWIN)]).await?;
    loop {
        if let Err(e) = load(&conn, &front).await {
            log::warn!("the script for the window in front: {e:#}");
        }
        // KWin starts again after a crash, without our script.
        owners.next().await.context("the bus is gone")?;
        *lock(&front) = Front::default();
    }
}

async fn load(conn: &Connection, front: &Shared) -> Result<()> {
    let kwin = fdo::DBusProxy::new(conn).await?.get_name_owner(BusName::try_from(KWIN)?).await?;
    lock(front).kwin = Some(kwin.to_string());

    let name = format!("{}.focus", vf_core::Profile::current().app_id);
    let me = conn.unique_name().context("no address on the bus")?;
    let dir = std::env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR is not set")?;
    let file = std::path::Path::new(&dir).join(format!("{name}.js"));
    std::fs::write(&file, SCRIPT.replace("ME", me.as_str()))?;

    let scripting = Some(SCRIPTING);
    // One from an earlier run of this profile.
    conn.call_method(Some(KWIN), "/Scripting", scripting, "unloadScript", &(&name,)).await?;
    let path = file.to_str().context("the path of the script")?;
    let loaded = conn.call_method(Some(KWIN), "/Scripting", scripting, "loadScript", &(path, &name)).await?;
    let id: i32 = loaded.body().deserialize()?;
    ensure!(id >= 0, "KWin did not take the script");
    let run = async |path: String| conn.call_method(Some(KWIN), path, Some("org.kde.kwin.Script"), "run", &()).await;
    if run(format!("/Scripting/Script{id}")).await.is_err() {
        // Plasma 5.
        run(format!("/{id}")).await?;
    }
    Ok(())
}

impl Desktop for Kwin {
    fn focused(&self) -> Option<Window> {
        lock(&self.front).window.clone()
    }
}

/// The number of the keyboard layout that is on.
pub(crate) fn layout(bus: &Bus) -> Option<u32> {
    let bus = bus.clone();
    let asked = bus::wait(Duration::from_millis(500), async move {
        let iface = Some("org.kde.KeyboardLayouts");
        let conn = bus.connect().await?;
        let reply = conn.call_method(Some("org.kde.keyboard"), "/Layouts", iface, "getLayout", &()).await?;
        Ok(reply.body().deserialize::<u32>()?)
    });
    asked.inspect_err(|e| log::info!("KDE does not say which keyboard layout is on: {e:#}")).ok()
}

#[cfg(test)]
mod tests {
    use super::super::bus::testing::Private;
    use super::*;
    use std::time::Instant;

    /// Runs the script as KWin would, as far as the test needs: it reads the address and calls it.
    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<Vec<String>>>);

    struct Script(String);

    #[zbus::interface(name = "org.kde.kwin.Scripting")]
    impl Fake {
        #[zbus(name = "loadScript")]
        async fn load_script(&self, path: &str, name: &str, #[zbus(connection)] conn: &Connection) -> i32 {
            self.0.lock().unwrap().push(format!("load {name}"));
            conn.object_server().at("/Scripting/Script3", Script(path.into())).await.unwrap();
            3
        }
        #[zbus(name = "unloadScript")]
        fn unload_script(&self, name: &str) -> bool {
            self.0.lock().unwrap().push(format!("unload {name}"));
            false
        }
    }

    #[zbus::interface(name = "org.kde.kwin.Script")]
    impl Script {
        #[zbus(name = "run")]
        async fn run(&self, #[zbus(connection)] conn: &Connection) {
            activate(conn, &address(&self.0), "{1}", "org.kde.kate").await;
        }
    }

    #[zbus::interface(name = "org.kde.KeyboardLayouts")]
    impl Fake2 {
        #[zbus(name = "getLayout")]
        fn get_layout(&self) -> u32 {
            1
        }
    }
    struct Fake2;

    fn address(script: &str) -> String {
        let text = std::fs::read_to_string(script).unwrap();
        text.split("callDBus(\"").nth(1).unwrap().split('"').next().unwrap().to_owned()
    }

    async fn activate(conn: &Connection, to: &str, id: &str, app: &str) {
        conn.call_method(Some(to), PATH, Some("voiceflow.Focus"), "Active", &(id, app)).await.unwrap();
    }

    async fn kwin(address: String, fake: Fake) -> Result<Connection> {
        let on = zbus::connection::Builder::address(address.as_str());
        Ok(on
            .serve_at("/Scripting", fake)
            .serve_at("/Layouts", Fake2)
            .name(KWIN)
            .name("org.kde.keyboard")
            .build()
            .await?)
    }

    #[track_caller]
    fn soon(what: &str, ok: impl Fn() -> bool) {
        let start = Instant::now();
        while !ok() {
            assert!(start.elapsed() < Duration::from_secs(5), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    const CAP: Duration = Duration::from_secs(5);

    #[test]
    fn it_follows_the_window_in_front_and_survives_a_restart_of_kwin() {
        let private = Private::start();
        let address = private.bus.0.clone().unwrap();
        let fake = Fake::default();
        let conn = bus::wait(CAP, kwin(address.clone(), fake.clone())).unwrap();
        let desktop = Kwin::start(private.bus.clone());
        let app = |d: &Kwin| d.focused().and_then(|w| w.app).map(|a| a.0);
        soon("the first window", || app(&desktop).as_deref() == Some("org.kde.kate"));
        assert_eq!(fake.0.lock().unwrap().len(), 2, "an old one is unloaded first");

        let name = format!("{}.focus.js", vf_core::Profile::current().app_id);
        let script = std::path::Path::new(&std::env::var_os("XDG_RUNTIME_DIR").unwrap()).join(name);
        let me = self::address(script.to_str().unwrap());
        let (to, from) = (me.clone(), conn.clone());
        bus::wait(CAP, async move {
            activate(&from, &to, "{2}", "/usr/share/applications/org.kde.konsole.desktop").await;
            Ok(())
        })
        .unwrap();
        assert_eq!(desktop.focused(), window("{2}", "org.kde.konsole"));

        // Another program can't tell us where the user is.
        let bus = private.bus.clone();
        bus::wait(CAP, async move {
            activate(&bus.connect().await?, &me, "{9}", "liar").await;
            Ok(())
        })
        .unwrap();
        assert_eq!(app(&desktop).as_deref(), Some("org.kde.konsole"));

        bus::wait(CAP, async move { Ok(conn.close().await?) }).unwrap();
        soon("nothing is in front without KWin", || desktop.focused().is_none());
        let _conn = bus::wait(CAP, kwin(address, fake)).unwrap();
        soon("the script is back", || app(&desktop).as_deref() == Some("org.kde.kate"));
        assert_eq!(layout(&private.bus), Some(1));
    }

    #[test]
    fn a_desktop_that_is_not_kde_names_no_window_and_no_layout() {
        let private = Private::start();
        let desktop = Kwin::start(private.bus.clone());
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(desktop.focused(), None);
        assert_eq!(layout(&private.bus), None);
    }
}
