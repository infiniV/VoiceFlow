//! GNOME tells no program which window is in front, but programs made with GTK say of their own windows whether they
//! are active, for screen readers (AT-SPI). That names GNOME's own apps and terminals. Browsers, Electron apps, kitty
//! and Alacritty say nothing, and then no window is named.

use std::sync::Arc;
use std::time::Duration;

use futures_util::future::join_all;
use tokio::sync::Mutex;
use vf_core::{AppId, Result};
use zbus::names::BusName;
use zbus::{Connection, OwnedObjectPath, Type, fdo};

use super::bus::{self, Bus};
use crate::Window;
use crate::pipeline::Desktop;
use crate::terminal::is_terminal;

/// The whole question. It is asked before and after a paste, so it must not be felt.
const CAP: Duration = Duration::from_millis(150);
/// A program that hangs keeps only itself out of the answer.
const APP_CAP: Duration = Duration::from_millis(80);

const ROOT: &str = "/org/a11y/atspi/accessible/root";
const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
/// `ATSPI_STATE_ACTIVE`.
const ACTIVE: u32 = 1 << 1;
/// Parts of the desktop: the shell, and the frames it draws around X11 windows.
const DESKTOP: [&str; 2] = ["gnome-shell", "mutter-x11-frames"];

pub(crate) struct Atspi {
    bus: Bus,
    /// To the bus of the screen readers, kept between questions.
    conn: Arc<Mutex<Option<Connection>>>,
}

impl Atspi {
    pub fn new(bus: Bus) -> Atspi {
        Atspi { bus, conn: Arc::default() }
    }
}

impl Desktop for Atspi {
    fn focused(&self) -> Option<Window> {
        let (bus, kept) = (self.bus.clone(), self.conn.clone());
        let asked = bus::wait(CAP, async move {
            let mut kept = kept.lock().await;
            // Out of its place while it is used: one that fails, or takes too long, is not used again.
            let conn = match kept.take() {
                Some(conn) => conn,
                None => connect(&bus).await?,
            };
            let window = front(&conn).await?;
            *kept = Some(conn);
            Ok(window)
        });
        asked.unwrap_or_else(|e| {
            log::info!("asking programs which window is active: {e:#}");
            None
        })
    }
}

async fn connect(bus: &Bus) -> Result<Connection> {
    let session = bus.connect().await?;
    let reply =
        session.call_method(Some("org.a11y.Bus"), "/org/a11y/bus", Some("org.a11y.Bus"), "GetAddress", &()).await?;
    let address: String = reply.body().deserialize()?;
    Ok(zbus::connection::Builder::address(address.as_str()).build().await?)
}

/// An object of a program: its address on the bus, and its path there.
type Object = (String, OwnedObjectPath);

async fn ask<T: serde::de::DeserializeOwned + Type>(conn: &Connection, (to, path): &Object, what: &str) -> Result<T> {
    let reply = conn.call_method(Some(to.as_str()), path, Some(ACCESSIBLE), what, &()).await?;
    Ok(reply.body().deserialize()?)
}

async fn front(conn: &Connection) -> Result<Option<Window>> {
    let registry = ("org.a11y.atspi.Registry".to_owned(), OwnedObjectPath::try_from(ROOT)?);
    let apps: Vec<Object> = ask(conn, &registry, "GetChildren").await?;
    let answers = join_all(apps.iter().map(|app| tokio::time::timeout(APP_CAP, active_of(conn, app)))).await;
    Ok(answers.into_iter().find_map(|a| a.ok()?.ok()?))
}

/// The active window of one program.
async fn active_of(conn: &Connection, app: &Object) -> Result<Option<Window>> {
    for window in ask::<Vec<Object>>(conn, app, "GetChildren").await? {
        let state: Vec<u32> = ask(conn, &window, "GetState").await?;
        if state.first().is_some_and(|s| s & ACTIVE != 0) {
            let name = name_of(conn, app).await?;
            if DESKTOP.contains(&name.as_str()) {
                return Ok(None);
            }
            let app = AppId(name);
            return Ok(Some(Window {
                id: format!("{}{}", window.0, window.1),
                app: (!app.0.is_empty()).then_some(app),
                pid: None,
            }));
        }
    }
    Ok(None)
}

/// What the program calls itself, or the name of its file if only that says it is a terminal.
async fn name_of(conn: &Connection, (to, path): &Object) -> Result<String> {
    let props = Some("org.freedesktop.DBus.Properties");
    let reply = conn.call_method(Some(to.as_str()), path, props, "Get", &(ACCESSIBLE, "Name")).await?;
    let name: String = reply.body().deserialize::<zbus::OwnedVariant>()?.try_into()?;
    if is_terminal(&AppId(name.clone())) || DESKTOP.contains(&name.as_str()) {
        return Ok(name);
    }
    let pid = fdo::DBusProxy::new(conn).await?.get_connection_unix_process_id(BusName::try_from(to.as_str())?).await?;
    let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok();
    let exe = exe.as_ref().and_then(|e| e.file_name()?.to_str()).map(|e| AppId(e.into()));
    Ok(exe.filter(is_terminal).map_or(name, |e| e.0))
}

#[cfg(test)]
mod tests {
    use super::super::bus::testing::Private;
    use super::*;
    use std::time::Instant;

    /// The session bus's word for where the bus of the screen readers is.
    struct A11y(String);

    #[zbus::interface(name = "org.a11y.Bus")]
    impl A11y {
        fn get_address(&self) -> String {
            self.0.clone()
        }
    }

    #[derive(Default)]
    struct Node {
        name: String,
        children: Arc<std::sync::Mutex<Vec<Object>>>,
        active: Arc<std::sync::atomic::AtomicBool>,
        hangs: bool,
    }

    #[zbus::interface(name = "org.a11y.atspi.Accessible")]
    impl Node {
        async fn get_children(&self) -> Vec<Object> {
            if self.hangs {
                std::future::pending::<()>().await;
            }
            self.children.lock().unwrap().clone()
        }
        fn get_state(&self) -> Vec<u32> {
            let active = self.active.load(std::sync::atomic::Ordering::Relaxed);
            // Enabled, showing and visible, as a real window also says.
            vec![1 << 8 | 1 << 25 | 1 << 30 | if active { ACTIVE } else { 0 }, 0]
        }
        #[zbus(property)]
        fn name(&self) -> String {
            self.name.clone()
        }
    }

    const FIRST: &str = "/org/a11y/atspi/accessible/1";

    struct World {
        address: String,
        apps: Arc<std::sync::Mutex<Vec<Object>>>,
        conns: Vec<Connection>,
        desktop: Atspi,
        _private: Private,
    }

    impl World {
        /// One bus stands for both.
        fn new() -> World {
            let private = Private::start();
            let address = private.bus.0.clone().unwrap();
            let (at, apps) = (address.clone(), Arc::new(std::sync::Mutex::new(vec![])));
            let root = Node { children: apps.clone(), ..Node::default() };
            let conn = bus::wait(Duration::from_secs(5), async move {
                let on = zbus::connection::Builder::address(at.as_str());
                let on = on.serve_at("/org/a11y/bus", A11y(at.clone())).serve_at(ROOT, root);
                Ok(on.name("org.a11y.Bus").name("org.a11y.atspi.Registry").build().await?)
            })
            .unwrap();
            World { address, apps, conns: vec![conn], desktop: Atspi::new(private.bus.clone()), _private: private }
        }

        /// A program with one window. The answer makes the window active or not.
        fn app(&mut self, name: &str, hangs: bool) -> Arc<std::sync::atomic::AtomicBool> {
            let (at, active) = (self.address.clone(), Arc::<std::sync::atomic::AtomicBool>::default());
            let children: Arc<std::sync::Mutex<Vec<Object>>> = Arc::default();
            let root = Node { name: name.into(), children: children.clone(), hangs, ..Node::default() };
            let window = Node { active: active.clone(), ..Node::default() };
            let conn = bus::wait(Duration::from_secs(5), async move {
                let on = zbus::connection::Builder::address(at.as_str());
                Ok(on.serve_at(ROOT, root).serve_at(FIRST, window).build().await?)
            })
            .unwrap();
            let me = conn.unique_name().unwrap().to_string();
            let object = |path: &str| (me.clone(), OwnedObjectPath::try_from(path).unwrap());
            children.lock().unwrap().push(object(FIRST));
            self.apps.lock().unwrap().push(object(ROOT));
            self.conns.push(conn);
            active
        }

        fn app_in_front(&self) -> Option<String> {
            self.desktop.focused().and_then(|w| w.app).map(|a| a.0)
        }
    }

    fn set(active: &std::sync::atomic::AtomicBool, on: bool) {
        active.store(on, std::sync::atomic::Ordering::Relaxed);
    }

    #[test]
    fn it_names_the_window_that_says_it_is_active() {
        let mut w = World::new();
        let (editor, terminal, shell) =
            (w.app("Text Editor", false), w.app("ptyxis", false), w.app("gnome-shell", false));
        assert_eq!(w.desktop.focused(), None, "a browser is in front, and says nothing");
        set(&editor, true);
        assert_eq!(w.app_in_front().as_deref(), Some("Text Editor"));
        let first = w.desktop.focused().unwrap();
        assert_eq!(w.desktop.focused().as_ref(), Some(&first), "the same window has the same id");
        set(&editor, false);
        set(&terminal, true);
        assert_eq!(w.app_in_front().as_deref(), Some("ptyxis"));
        assert_ne!(w.desktop.focused().unwrap().id, first.id);
        set(&terminal, false);
        set(&shell, true);
        assert_eq!(w.desktop.focused(), None, "the desktop itself is no window");
    }

    #[test]
    fn a_program_that_hangs_costs_little_and_hides_nobody() {
        let mut w = World::new();
        w.app("stuck", true);
        set(&w.app("Text Editor", false), true);
        w.desktop.focused();
        let start = Instant::now();
        assert_eq!(w.app_in_front().as_deref(), Some("Text Editor"));
        assert!(start.elapsed() < CAP + Duration::from_millis(50));
    }

    #[test]
    fn a_desktop_without_accessibility_names_no_window() {
        let private = Private::start();
        assert_eq!(Atspi::new(private.bus.clone()).focused(), None);
    }
}
