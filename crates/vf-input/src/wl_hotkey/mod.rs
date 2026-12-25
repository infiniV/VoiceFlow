//! Global hotkeys asked for straight from the compositor, with nothing to add to its settings file.
//!
//! It runs on its own thread and its own Wayland connection. A chord is asked for as a whole: when the compositor
//! refuses any part of it, the rest is given back, so one press never comes from two places.

#[cfg(test)]
mod fake;
mod protocol;

use crate::keys::{keysym, modifier_keysym_code};
use crate::reach::{Route, only_a_tap};
use crate::{Action, HotkeyEvent, app_id, bindings_of};
use anyhow::{Context, anyhow};
use protocol::vicinae::{vicinae_hotkey_manager_v1 as v_manager, vicinae_hotkey_v1 as v_hotkey};
use protocol::xx::{xx_hotkey_manager_v1 as x_manager, xx_hotkey_v1 as x_hotkey};
use rustix::event::{EventfdFlags, PollFd, PollFlags, Timespec, eventfd, poll};
use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, watch};
use vf_core::{Chord, Hotkeys, Key, Result};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, WEnum};

pub(crate) type Routes = HashMap<Action, Route>;

const RECONNECT: Duration = Duration::from_secs(1);
const FIRST_ANSWER: Duration = Duration::from_secs(2);
const ANSWER: Duration = Duration::from_secs(1);

/// Where the compositor is. The tests bring their own.
pub(crate) struct Place {
    pub connect: Box<dyn Fn() -> Result<Connection> + Send>,
    /// Hyprland's socket directory: whether the screen is locked, and when the settings file was read again.
    pub hyprland: Option<PathBuf>,
}

impl Place {
    pub fn here() -> Place {
        let hyprland = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")
            .zip(std::env::var_os("XDG_RUNTIME_DIR"))
            .map(|(id, run)| PathBuf::from(run).join("hypr").join(id));
        Place { connect: Box::new(|| Ok(Connection::connect_to_env()?)), hyprland }
    }
}

/// The ways to press a chord, each a keysym and the modifiers held before it. A chord of modifiers has one per
/// modifier, so they can be pressed in any order. `None` when the protocols can't name the chord.
fn ways(chord: &Chord) -> Option<Vec<(u32, u32)>> {
    let bit = |k: Key| match k {
        Key::Shift => Some(1),
        Key::Ctrl => Some(2),
        Key::Alt => Some(4),
        Key::Super => Some(8),
        _ => None,
    };
    let mods: Vec<(Key, u32)> = chord.modifiers().map(|m| Some((m, bit(m)?))).collect::<Option<_>>()?;
    let all: u32 = mods.iter().map(|(_, b)| b).sum();
    match chord.key() {
        Some(k) => Some(vec![(keysym(k)?, all)]),
        None => mods.iter().map(|(m, b)| Some((modifier_keysym_code(*m)?, all & !b))).collect(),
    }
}

enum Cmd {
    Update(Hotkeys, oneshot::Sender<Result<()>>),
}

/// The hotkeys this process asked the compositor for. Dropping it gives them back.
pub(crate) struct Direct {
    cmd: Option<Sender<Cmd>>,
    wake: Arc<OwnedFd>,
    routes: watch::Receiver<Routes>,
}

impl Direct {
    /// Returns once the compositor has answered for every chord.
    pub async fn start(b: &Hotkeys, events: mpsc::UnboundedSender<HotkeyEvent>, place: Place) -> Result<Direct> {
        let (cmd, cmds) = channel();
        let wake = Arc::new(eventfd(0, EventfdFlags::NONBLOCK | EventfdFlags::CLOEXEC)?);
        let (routes, seen) = watch::channel(Routes::new());
        let (ready, answered) = oneshot::channel();
        let worker = Worker {
            place,
            events,
            routes,
            cmds,
            wake: wake.clone(),
            bindings: b.clone(),
            slots: vec![],
            waiting: vec![ready],
            next_id: 0,
        };
        std::thread::Builder::new().name("vf-input-wayland".into()).spawn(move || worker.run())?;
        let direct = Direct { cmd: Some(cmd), wake, routes: seen };
        tokio::time::timeout(FIRST_ANSWER, answered)
            .await
            .context("the compositor did not answer")?
            .map_err(|_| anyhow!("the hotkey thread ended"))??;
        Ok(direct)
    }

    pub async fn update(&self, b: &Hotkeys) -> Result<()> {
        let (reply, answered) = oneshot::channel();
        let cmd = self.cmd.as_ref().context("the hotkey thread ended")?;
        cmd.send(Cmd::Update(b.clone(), reply)).map_err(|_| anyhow!("the hotkey thread ended"))?;
        self.wake();
        tokio::time::timeout(ANSWER, answered)
            .await
            .context("the compositor did not answer")?
            .map_err(|_| anyhow!("the hotkey thread ended"))?
    }

    pub fn routes(&self) -> watch::Receiver<Routes> {
        self.routes.clone()
    }

    fn wake(&self) {
        if let Err(e) = rustix::io::write(&*self.wake, &1u64.to_ne_bytes()) {
            log::warn!("hotkeys: could not wake the hotkey thread: {e}");
        }
    }
}

impl Drop for Direct {
    fn drop(&mut self) {
        self.cmd = None;
        self.wake();
    }
}

/// What the compositor said about one hotkey object, by the id it was asked with.
enum Said {
    Bound,
    Denied(Route, String),
    /// `again` when it may be asked for once the settings file changes.
    Revoked(Route, bool, String),
    Pressed,
    Released,
}

#[derive(Default)]
struct Heard(Vec<(u64, Said)>);

enum Manager {
    Vicinae(v_manager::VicinaeHotkeyManagerV1),
    Xx(x_manager::XxHotkeyManagerV1),
}

enum Object {
    Vicinae(v_hotkey::VicinaeHotkeyV1),
    Xx(x_hotkey::XxHotkeyV1),
}

impl Object {
    fn destroy(&self) {
        match self {
            Object::Vicinae(o) => o.destroy(),
            Object::Xx(o) => o.destroy(),
        }
    }
}

struct Client {
    conn: Connection,
    queue: EventQueue<Heard>,
    manager: Manager,
    /// Hyprland 0.57 brought `xx_hotkey_v1` and made modifier keys taps on both protocols.
    taps: bool,
}

enum NoClient {
    /// The compositor can't be reached right now.
    Unreachable(anyhow::Error),
    /// It is there and has no hotkey protocol.
    NoProtocol,
}

impl Client {
    fn connect(place: &Place) -> std::result::Result<Client, NoClient> {
        let conn = (place.connect)().map_err(NoClient::Unreachable)?;
        let (globals, queue) =
            registry_queue_init::<Heard>(&conn).map_err(|e| NoClient::Unreachable(anyhow::Error::new(e)))?;
        let qh = queue.handle();
        let taps = globals.contents().with_list(|l| l.iter().any(|g| g.interface == "xx_hotkey_manager_v1"));
        let manager = if let Ok(m) = globals.bind(&qh, 1..=1, ()) {
            Manager::Vicinae(m)
        } else if let Ok(m) = globals.bind::<x_manager::XxHotkeyManagerV1, _, _>(&qh, 1..=1, ()) {
            m.set_app_id(app_id().into());
            Manager::Xx(m)
        } else {
            return Err(NoClient::NoProtocol);
        };
        Ok(Client { conn, queue, manager, taps })
    }

    fn ask(&self, id: u64, (sym, mods): (u32, u32), description: &str) -> Object {
        let qh: QueueHandle<Heard> = self.queue.handle();
        match &self.manager {
            Manager::Vicinae(m) => {
                let mods = v_manager::Modifiers::from_bits_truncate(mods);
                Object::Vicinae(m.bind(sym, mods, None, app_id().into(), description.into(), &qh, id))
            }
            Manager::Xx(m) => {
                let o = m.create_hotkey(&qh, id);
                o.set_description(description.into());
                o.set_key_trigger(sym, x_manager::Modifiers::from_bits_truncate(mods));
                o.commit();
                Object::Xx(o)
            }
        }
    }
}

struct Asked {
    id: u64,
    object: Object,
    bound: bool,
    down: bool,
}

/// One action and what was asked for it.
struct Slot {
    action: Action,
    chord: Chord,
    asked: Vec<Asked>,
    route: Option<Route>,
    /// Ask again when Hyprland reads its settings file again.
    again: bool,
    /// The file was read again while a question was open. A refusal that comes now may be about the old file.
    stale: bool,
}

impl Slot {
    fn is_direct(&self) -> bool {
        !self.asked.is_empty() && self.asked.iter().all(|a| a.bound)
    }

    /// Gives back everything asked for. True when a key was down, whose release will now never come.
    fn give_back(&mut self, route: Route, again: bool) -> bool {
        let down = self.asked.iter().any(|a| a.down);
        for a in self.asked.drain(..) {
            a.object.destroy();
        }
        (self.route, self.again) = (Some(route), again);
        down
    }
}

enum End {
    Stop,
    Lost,
    /// The compositor called something we sent an error. Asking again would only repeat it.
    Broken,
}

struct Worker {
    place: Place,
    events: mpsc::UnboundedSender<HotkeyEvent>,
    routes: watch::Sender<Routes>,
    cmds: Receiver<Cmd>,
    wake: Arc<OwnedFd>,
    bindings: Hotkeys,
    slots: Vec<Slot>,
    waiting: Vec<oneshot::Sender<Result<()>>>,
    next_id: u64,
}

impl Worker {
    fn run(mut self) {
        let mut first = true;
        loop {
            match Client::connect(&self.place) {
                Ok(client) => match self.serve(client) {
                    End::Stop => return,
                    End::Lost => log::warn!("hotkeys: lost the compositor; trying again"),
                    End::Broken => return self.without(),
                },
                Err(NoClient::NoProtocol) if first => return self.fail(anyhow!("no hotkey protocol here")),
                Err(NoClient::Unreachable(e)) if first => return self.fail(e),
                Err(NoClient::NoProtocol) => return self.without(),
                Err(NoClient::Unreachable(e)) => log::debug!("hotkeys: compositor still away: {e:#}"),
            }
            first = false;
            // A key that was down stays down: the app's own limits end the take, and a compositor that died says nothing
            // about fingers.
            self.slots.clear();
            match self.cmds.recv_timeout(RECONNECT) {
                Ok(Cmd::Update(b, reply)) => {
                    self.bindings = b;
                    let _ = reply.send(Ok(()));
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn fail(self, e: anyhow::Error) {
        for w in self.waiting {
            let _ = w.send(Err(anyhow!("{e:#}")));
        }
    }

    /// The protocol is gone for good. Keeps saying so, so that another source can stand in.
    fn without(mut self) {
        log::warn!("hotkeys: the compositor no longer gives out hotkeys");
        loop {
            self.slots.clear();
            self.routes.send_replace(bindings_of(&self.bindings).map(|(a, _)| (a, Route::NotOffered)).collect());
            for w in self.waiting.drain(..) {
                let _ = w.send(Ok(()));
            }
            match self.cmds.recv() {
                Ok(Cmd::Update(b, reply)) => {
                    self.bindings = b;
                    self.waiting.push(reply);
                }
                Err(_) => return,
            }
        }
    }

    fn serve(&mut self, mut client: Client) -> End {
        let mut heard = Heard::default();
        let mut reloads: Option<Reloads> = None;
        self.ask_all(&client);
        loop {
            if client.queue.dispatch_pending(&mut heard).is_err() {
                return lost(&client);
            }
            for (id, said) in heard.0.drain(..) {
                self.hear(id, said);
            }
            self.ask_the_stale(&client);
            self.publish();
            let refused = self.slots.iter().any(|s| s.again);
            if !refused {
                reloads = None;
            } else if reloads.is_none()
                && let Some(dir) = &self.place.hyprland
            {
                reloads = Reloads::connect(dir);
                if reloads.is_some() {
                    // The file may have changed between the refusal and now.
                    self.ask_again(&client);
                }
            }
            match client.conn.flush() {
                Ok(()) => {}
                Err(wayland_client::backend::WaylandError::Io(e)) if e.kind() == ErrorKind::WouldBlock => {}
                Err(_) => return lost(&client),
            }
            let Some(guard) = client.queue.prepare_read() else { continue };
            let retry = (refused && reloads.is_none() && self.place.hyprland.is_some())
                .then_some(Timespec { tv_sec: 1, tv_nsec: 0 });
            let conn_fd = guard.connection_fd();
            let mut fds = vec![PollFd::new(&conn_fd, PollFlags::IN), PollFd::new(&*self.wake, PollFlags::IN)];
            if let Some(r) = &reloads {
                fds.push(PollFd::new(&r.socket, PollFlags::IN));
            }
            match poll(&mut fds, retry.as_ref()) {
                Ok(_) | Err(rustix::io::Errno::INTR) => {}
                Err(e) => {
                    log::error!("hotkeys: poll failed: {e}");
                    return End::Lost;
                }
            }
            let ready: Vec<bool> = fds.iter().map(|f| !f.revents().is_empty()).collect();
            drop(fds);
            if ready[0] {
                match guard.read() {
                    Ok(_) => {}
                    Err(wayland_client::backend::WaylandError::Io(e)) if e.kind() == ErrorKind::WouldBlock => {}
                    Err(_) => {
                        // What arrived before the end still counts.
                        let _ = client.queue.dispatch_pending(&mut heard);
                        for (id, said) in heard.0.drain(..) {
                            self.hear(id, said);
                        }
                        return lost(&client);
                    }
                }
            } else {
                drop(guard);
            }
            if ready[1] {
                let mut buf = [0u8; 8];
                let _ = rustix::io::read(&*self.wake, &mut buf);
            }
            if ready.get(2) == Some(&true) {
                match reloads.as_mut().map(Reloads::read) {
                    Some(Ok(true)) => self.ask_again(&client),
                    Some(Ok(false)) | None => {}
                    Some(Err(_)) => reloads = None,
                }
            }
            loop {
                match self.cmds.try_recv() {
                    Ok(Cmd::Update(b, reply)) => {
                        self.bindings = b;
                        self.waiting.push(reply);
                        for mut s in std::mem::take(&mut self.slots) {
                            if s.give_back(Route::NotOffered, false) {
                                self.send(HotkeyEvent::Released(s.action));
                            }
                        }
                        self.ask_all(&client);
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return End::Stop,
                }
            }
        }
    }

    fn send(&self, ev: HotkeyEvent) {
        let _ = self.events.send(ev);
    }

    fn ask_all(&mut self, client: &Client) {
        self.slots = bindings_of(&self.bindings)
            .map(|(action, chord)| Slot {
                action,
                chord: chord.clone(),
                asked: vec![],
                route: None,
                again: false,
                stale: false,
            })
            .collect();
        self.ask(client, |_| true);
    }

    fn ask_again(&mut self, client: &Client) {
        for slot in &mut self.slots {
            slot.stale = slot.again && !slot.asked.is_empty();
        }
        self.ask(client, |s| s.again);
    }

    /// Asks once more for what was refused by an answer from before the file was read again.
    fn ask_the_stale(&mut self, client: &Client) {
        if self.slots.iter().any(|s| s.stale && s.asked.is_empty()) {
            self.ask(client, |s| s.stale && s.again);
            for slot in &mut self.slots {
                slot.stale = false;
            }
        }
    }

    fn ask(&mut self, client: &Client, which: impl Fn(&Slot) -> bool) {
        for slot in self.slots.iter_mut().filter(|s| which(s) && s.asked.is_empty()) {
            let ways = ways(&slot.chord).filter(|w| !w.is_empty() && !(client.taps && only_a_tap(&slot.chord)));
            let Some(ways) = ways else {
                slot.route = Some(Route::NotOffered);
                continue;
            };
            for way in ways {
                self.next_id += 1;
                let object = client.ask(self.next_id, way, &slot.action.description());
                slot.asked.push(Asked { id: self.next_id, object, bound: false, down: false });
            }
        }
    }

    fn hear(&mut self, id: u64, said: Said) {
        // Not found: the chord was given back while this was on its way.
        let Some((slot, i)) =
            self.slots.iter_mut().find_map(|s| s.asked.iter().position(|a| a.id == id).map(|i| (s, i)))
        else {
            return;
        };
        let action = slot.action;
        match said {
            Said::Bound => {
                slot.asked[i].bound = true;
                if slot.is_direct() {
                    (slot.route, slot.again) = (Some(Route::Direct), false);
                }
            }
            Said::Denied(route, why) => {
                log::info!("hotkeys: {} ({}) refused: {why}", action.id(), slot.chord);
                slot.give_back(route, route == Route::Taken);
            }
            Said::Revoked(route, again, why) => {
                log::warn!("hotkeys: {} ({}) taken away: {why}", action.id(), slot.chord);
                if slot.give_back(route, again) {
                    self.send(HotkeyEvent::Released(action));
                }
            }
            Said::Pressed => {
                if !slot.is_direct() {
                    return;
                }
                if self.place.hyprland.as_deref().is_some_and(locked) {
                    log::info!("hotkeys: the screen is locked; {} ignored", action.id());
                    return;
                }
                slot.asked[i].down = true;
                self.send(HotkeyEvent::Pressed(action));
            }
            Said::Released => {
                // Only the end of a press that was passed on.
                if std::mem::take(&mut slot.asked[i].down) {
                    self.send(HotkeyEvent::Released(action));
                }
            }
        }
    }

    /// Once every chord has its answer, tells whoever asked.
    fn publish(&mut self) {
        let Some(now) = self.slots.iter().map(|s| Some((s.action, s.route?))).collect::<Option<Routes>>() else {
            return;
        };
        self.routes.send_if_modified(|r| {
            let changed = *r != now;
            *r = now;
            changed
        });
        for w in self.waiting.drain(..) {
            let _ = w.send(Ok(()));
        }
    }
}

fn lost(client: &Client) -> End {
    match client.conn.protocol_error() {
        Some(e) => {
            log::error!("hotkeys: the compositor refused a request: {e}");
            End::Broken
        }
        None => End::Lost,
    }
}

/// Hyprland's event socket, read for one thing: the settings file was read again.
struct Reloads {
    socket: UnixStream,
    line: Vec<u8>,
}

impl Reloads {
    fn connect(dir: &Path) -> Option<Reloads> {
        let socket = UnixStream::connect(dir.join(".socket2.sock")).ok()?;
        socket.set_nonblocking(true).ok()?;
        Some(Reloads { socket, line: vec![] })
    }

    fn read(&mut self) -> std::io::Result<bool> {
        let (mut buf, mut reloaded) = ([0u8; 4096], false);
        loop {
            match self.socket.read(&mut buf) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(n) => {
                    for b in &buf[..n] {
                        if *b == b'\n' {
                            reloaded |= self.line.starts_with(b"configreloaded>>");
                            self.line.clear();
                        } else {
                            self.line.push(*b);
                        }
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(reloaded),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }
}

/// Hyprland passes these hotkeys on while its screen is locked, which its own binds don't do.
/// Anything but a clear yes counts as unlocked.
fn locked(dir: &Path) -> bool {
    let ask = || -> std::io::Result<String> {
        let mut s = UnixStream::connect(dir.join(".socket.sock"))?;
        s.set_read_timeout(Some(Duration::from_millis(50)))?;
        s.set_write_timeout(Some(Duration::from_millis(50)))?;
        s.write_all(b"j/locked")?;
        let mut out = String::new();
        s.read_to_string(&mut out)?;
        Ok(out)
    };
    ask().is_ok_and(|s| s.split_whitespace().collect::<String>().contains("\"locked\":true"))
}

impl Dispatch<WlRegistry, GlobalListContents> for Heard {
    fn event(
        _: &mut Heard,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Heard>,
    ) {
    }
}

impl Dispatch<v_manager::VicinaeHotkeyManagerV1, ()> for Heard {
    fn event(
        _: &mut Heard,
        _: &v_manager::VicinaeHotkeyManagerV1,
        _: v_manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Heard>,
    ) {
    }
}

impl Dispatch<x_manager::XxHotkeyManagerV1, ()> for Heard {
    fn event(
        _: &mut Heard,
        _: &x_manager::XxHotkeyManagerV1,
        _: x_manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Heard>,
    ) {
    }
}

impl Dispatch<v_hotkey::VicinaeHotkeyV1, u64> for Heard {
    fn event(
        heard: &mut Heard,
        _: &v_hotkey::VicinaeHotkeyV1,
        event: v_hotkey::Event,
        id: &u64,
        _: &Connection,
        _: &QueueHandle<Heard>,
    ) {
        use v_hotkey::{DenyReason, Event, RevokeReason};
        let said = match event {
            Event::Bound => Said::Bound,
            Event::Denied { reason: WEnum::Value(DenyReason::AlreadyBound), message } => {
                Said::Denied(Route::Taken, message)
            }
            Event::Denied { message, .. } => Said::Denied(Route::NotOffered, message),
            Event::Revoked { reason: WEnum::Value(RevokeReason::Superseded), message } => {
                Said::Revoked(Route::Taken, true, message)
            }
            Event::Revoked { message, .. } => Said::Revoked(Route::NotOffered, false, message),
            Event::Pressed { .. } => Said::Pressed,
            Event::Released { .. } => Said::Released,
        };
        heard.0.push((*id, said));
    }
}

impl Dispatch<x_hotkey::XxHotkeyV1, u64> for Heard {
    fn event(
        heard: &mut Heard,
        _: &x_hotkey::XxHotkeyV1,
        event: x_hotkey::Event,
        id: &u64,
        _: &Connection,
        _: &QueueHandle<Heard>,
    ) {
        use x_hotkey::{DenyReason, Event};
        let said = match event {
            Event::Bound => Said::Bound,
            Event::Denied { reason: WEnum::Value(DenyReason::AlreadyBound), message } => {
                Said::Denied(Route::Taken, message)
            }
            Event::Denied { message, .. } => Said::Denied(Route::NotOffered, message),
            // The protocol says: "must not silently commit the same trigger again".
            Event::Revoked { message } => Said::Revoked(Route::Taken, false, message),
            Event::Triggered { .. } => Said::Pressed,
            Event::Released { .. } => Said::Released,
        };
        heard.0.push((*id, said));
    }
}

#[cfg(test)]
mod tests;
