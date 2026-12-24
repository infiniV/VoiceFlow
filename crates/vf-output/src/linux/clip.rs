use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, anyhow};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::pipe::{PipeFlags, pipe_with};
use vf_core::Result;
use wayland_client::backend::ObjectId;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, event_created_child};
use wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1};
use wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_manager_v1::ZwlrDataControlManagerV1;
use wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_offer_v1::{self, ZwlrDataControlOfferV1};
use wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_source_v1::{self, ZwlrDataControlSourceV1};

use crate::pipeline::ClipboardSink;
use crate::restore::{Pending, Role};

const TEXT_MIMES: [&str; 5] = ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING", "STRING", "TEXT"];
const SENSITIVE_MIME: &str = "x-kde-passwordManagerHint";
const SKIP_MIMES: [&str; 5] = ["TARGETS", "MULTIPLE", "TIMESTAMP", "SAVE_TARGETS", SENSITIVE_MIME];
const SNAPSHOT_TIMEOUT: Duration = Duration::from_millis(250);
const SNAPSHOT_MAX_BYTES: usize = 64 << 20;

type Data = Arc<Vec<(String, Vec<u8>)>>;
/// A selection's contents; `None` when it was empty.
type Snap = Option<Data>;

/// CLIPBOARD and PRIMARY through `zwlr_data_control_v1`, served from a background thread that answers the
/// target's reads and restores the previous contents after them.
pub(crate) struct DataControlClipboard {
    handle: Mutex<Option<Handle>>,
}

struct Handle {
    tx: Sender<Cmd>,
    wake: OwnedFd,
}

enum Cmd {
    Set { text: String, transient: bool, restore: bool, reply: SyncSender<Result<()>> },
    Arm(Instant),
    Disarm,
}

impl DataControlClipboard {
    pub fn new() -> DataControlClipboard {
        DataControlClipboard { handle: Mutex::new(None) }
    }

    fn send(&self, make: impl Fn() -> Cmd) -> Result<()> {
        let mut guard = self.handle.lock().unwrap_or_else(|e| e.into_inner());
        for _ in 0..2 {
            if guard.is_none() {
                *guard = Some(spawn()?);
            }
            let h = guard.as_ref().expect("spawned");
            if h.tx.send(make()).is_ok() {
                let _ = rustix::io::write(&h.wake, &[1]);
                return Ok(());
            }
            *guard = None;
        }
        Err(anyhow!("clipboard thread exited"))
    }

    fn set(&self, text: &str, transient: bool, restore: bool) -> Result<()> {
        let (reply, rx) = mpsc::sync_channel(1);
        self.send(|| Cmd::Set { text: text.to_owned(), transient, restore, reply: reply.clone() })?;
        drop(reply);
        rx.recv_timeout(Duration::from_secs(2)).context("clipboard thread did not answer")?
    }
}

impl ClipboardSink for DataControlClipboard {
    fn set_transient(&self, text: &str, restore: bool) -> Result<()> {
        self.set(text, true, restore)
    }

    fn arm(&self, chord_at: Instant) {
        let _ = self.send(|| Cmd::Arm(chord_at));
    }

    fn disarm(&self) {
        let _ = self.send(|| Cmd::Disarm);
    }

    fn copy(&self, text: &str) -> Result<()> {
        self.set(text, false, false)
    }
}

/// Reads PRIMARY as text through a short-lived data-control connection (command mode). `None` when PRIMARY is
/// empty, not text, marked as a password, or unreadable within `timeout`.
pub(crate) fn read_primary(timeout: Duration) -> Option<String> {
    let server = Server::connect().map_err(|e| log::debug!("PRIMARY: {e:#}")).ok()?;
    if server.manager.version() < 2 {
        log::debug!("PRIMARY: data-control v1 has no primary selection");
        return None;
    }
    let offer = server.st.selection[Role::Primary.index()].clone()?;
    let mimes = server.st.offers.get(&offer.id())?;
    if mimes.iter().any(|m| m == SENSITIVE_MIME) {
        return None;
    }
    let mime = TEXT_MIMES.iter().find(|t| mimes.iter().any(|m| m == *t))?;
    match server.read_offer_within(&offer, &[mime.to_string()], timeout) {
        Ok(data) => data.into_iter().next().map(|(_, bytes)| String::from_utf8_lossy(&bytes).into_owned()),
        Err(e) => {
            log::warn!("reading PRIMARY: {e:#}");
            None
        }
    }
}

fn spawn() -> Result<Handle> {
    let (wake_r, wake_w) = pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK)?;
    let (tx, rx) = mpsc::channel();
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    std::thread::Builder::new().name("vf-clipboard".into()).spawn(move || {
        let server = match Server::connect() {
            Ok(s) => {
                let _ = ready_tx.send(Ok(()));
                s
            }
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        };
        if let Err(e) = server.run(rx, wake_r) {
            log::warn!("clipboard thread stopped: {e:#}");
        }
    })?;
    ready_rx.recv().context("clipboard thread died")??;
    Ok(Handle { tx, wake: wake_w })
}

struct Owned {
    source: ZwlrDataControlSourceV1,
    data: Data,
    transient: bool,
}

#[derive(Default)]
struct St {
    offers: HashMap<ObjectId, Vec<String>>,
    selection: [Option<ZwlrDataControlOfferV1>; 2],
    owned: [Option<Owned>; 2],
    reads: Vec<Instant>,
    replaced: Vec<Role>,
    finished: bool,
}

struct Server {
    conn: Connection,
    queue: EventQueue<St>,
    qh: QueueHandle<St>,
    manager: ZwlrDataControlManagerV1,
    device: ZwlrDataControlDeviceV1,
    st: St,
    pending: Option<Pending<Snap>>,
}

impl Server {
    fn connect() -> Result<Server> {
        let conn = Connection::connect_to_env().context("no Wayland display")?;
        let (globals, mut queue) = registry_queue_init::<St>(&conn)?;
        let qh = queue.handle();
        let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=9, ()).context("no wl_seat")?;
        let manager: ZwlrDataControlManagerV1 =
            globals.bind(&qh, 1..=2, ()).context("compositor lacks zwlr_data_control_manager_v1")?;
        let device = manager.get_data_device(&seat, &qh, ());
        let mut st = St::default();
        queue.roundtrip(&mut st)?;
        Ok(Server { conn, queue, qh, manager, device, st, pending: None })
    }

    fn run(mut self, rx: Receiver<Cmd>, wake: OwnedFd) -> Result<()> {
        loop {
            let timeout = self.pending.as_ref().and_then(|p| p.deadline()).map(|d| {
                let left = d.saturating_duration_since(Instant::now());
                Timespec { tv_sec: left.as_secs() as _, tv_nsec: left.subsec_nanos() as _ }
            });
            self.conn.flush()?;
            self.queue.dispatch_pending(&mut self.st)?;
            if let Some(guard) = self.queue.prepare_read() {
                let conn_fd = guard.connection_fd();
                let mut fds = [PollFd::new(&conn_fd, PollFlags::IN), PollFd::new(&wake, PollFlags::IN)];
                match poll(&mut fds, timeout.as_ref()) {
                    Ok(_) | Err(rustix::io::Errno::INTR) => {}
                    Err(e) => return Err(e.into()),
                }
                let readable = !fds[0].revents().is_empty();
                let woken = !fds[1].revents().is_empty();
                if readable {
                    match guard.read() {
                        Ok(_) => {}
                        Err(wayland_client::backend::WaylandError::Io(e))
                            if e.kind() == std::io::ErrorKind::WouldBlock => {}
                        Err(e) => return Err(e.into()),
                    }
                } else {
                    drop(guard);
                }
                if woken {
                    let mut buf = [0u8; 64];
                    while matches!(rustix::io::read(&wake, &mut buf), Ok(n) if n > 0) {}
                }
            }
            self.queue.dispatch_pending(&mut self.st)?;
            if self.st.finished {
                return Err(anyhow!("data-control device finished"));
            }
            loop {
                match rx.try_recv() {
                    Ok(cmd) => self.handle(cmd),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(()),
                }
            }
            self.track();
        }
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Set { text, transient, restore, reply } => {
                let _ = reply.send(self.set(text, transient, restore));
            }
            Cmd::Arm(at) => {
                if let Some(p) = &mut self.pending {
                    p.arm(at);
                }
            }
            Cmd::Disarm => self.pending = None,
        }
    }

    fn set(&mut self, text: String, transient: bool, restore: bool) -> Result<()> {
        self.queue.roundtrip(&mut self.st)?;
        self.track();
        self.pending = if transient && restore {
            let clip = self.snapshot(Role::Clipboard);
            let primary = self.snapshot(Role::Primary);
            Some(Pending::new(clip, primary))
        } else {
            None
        };
        let mut data: Vec<(String, Vec<u8>)> =
            TEXT_MIMES.iter().map(|m| (m.to_string(), text.as_bytes().to_vec())).collect();
        if transient {
            data.push((SENSITIVE_MIME.into(), b"secret".to_vec()));
        }
        let data = Arc::new(data);
        self.offer(Role::Clipboard, Some(data.clone()), transient);
        self.offer(Role::Primary, Some(data), transient);
        self.queue.roundtrip(&mut self.st)?;
        self.st.reads.clear();
        Ok(())
    }

    fn snapshot(&mut self, role: Role) -> Snap {
        if let Some(owned) = &self.st.owned[role.index()] {
            if owned.transient
                && let Some(saved) = self.pending.as_ref().and_then(|p| p.saved(role))
            {
                return saved.clone();
            }
            return Some(owned.data.clone());
        }
        let offer = self.st.selection[role.index()].clone()?;
        let mimes = self.st.offers.get(&offer.id()).cloned().unwrap_or_default();
        match self.read_offer(&offer, &mimes) {
            Ok(data) if !data.is_empty() => Some(Arc::new(data)),
            Ok(_) => None,
            Err(e) => {
                log::warn!("could not read the previous {role:?} selection: {e:#}");
                None
            }
        }
    }

    fn read_offer(&self, offer: &ZwlrDataControlOfferV1, mimes: &[String]) -> Result<Vec<(String, Vec<u8>)>> {
        self.read_offer_within(offer, mimes, SNAPSHOT_TIMEOUT)
    }

    fn read_offer_within(
        &self,
        offer: &ZwlrDataControlOfferV1,
        mimes: &[String],
        timeout: Duration,
    ) -> Result<Vec<(String, Vec<u8>)>> {
        let mut readers = Vec::new();
        let mut writers = Vec::new();
        for mime in mimes.iter().filter(|m| !SKIP_MIMES.contains(&m.as_str())).take(32) {
            let (r, w) = pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK)?;
            offer.receive(mime.clone(), w.as_fd());
            readers.push((mime.clone(), r, Vec::new(), false));
            writers.push(w);
        }
        self.conn.flush()?;
        drop(writers);
        let deadline = Instant::now() + timeout;
        let mut total = 0usize;
        while readers.iter().any(|r| !r.3) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let ts = Timespec { tv_sec: 0, tv_nsec: left.subsec_nanos() as _ };
            let open: Vec<usize> = (0..readers.len()).filter(|&i| !readers[i].3).collect();
            let mut fds: Vec<PollFd> = open.iter().map(|&i| PollFd::new(&readers[i].1, PollFlags::IN)).collect();
            match poll(&mut fds, Some(&ts)) {
                Ok(_) | Err(rustix::io::Errno::INTR) => {}
                Err(e) => return Err(e.into()),
            }
            let ready: Vec<usize> =
                open.iter().zip(fds.iter()).filter(|(_, f)| !f.revents().is_empty()).map(|(&i, _)| i).collect();
            drop(fds);
            for i in ready {
                let (_, fd, buf, done) = &mut readers[i];
                let mut file = std::fs::File::from(fd.try_clone()?);
                let mut chunk = [0u8; 16384];
                loop {
                    match file.read(&mut chunk) {
                        Ok(0) => {
                            *done = true;
                            break;
                        }
                        Ok(n) => {
                            buf.extend_from_slice(&chunk[..n]);
                            total += n;
                            if total > SNAPSHOT_MAX_BYTES {
                                return Err(anyhow!("previous clipboard is larger than 64 MiB"));
                            }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                        Err(e) => return Err(e.into()),
                    }
                }
            }
        }
        Ok(readers.into_iter().filter(|r| r.3).map(|(m, _, b, _)| (m, b)).collect())
    }

    fn offer(&mut self, role: Role, data: Snap, transient: bool) {
        let old = self.st.owned[role.index()].take();
        match data {
            Some(data) if !data.is_empty() => {
                let source = self.manager.create_data_source(&self.qh, ());
                for (mime, _) in data.iter() {
                    source.offer(mime.clone());
                }
                match role {
                    Role::Clipboard => self.device.set_selection(Some(&source)),
                    Role::Primary if self.manager.version() >= 2 => self.device.set_primary_selection(Some(&source)),
                    Role::Primary => {
                        source.destroy();
                        return;
                    }
                }
                self.st.owned[role.index()] = Some(Owned { source, data, transient });
            }
            _ => match role {
                Role::Clipboard => self.device.set_selection(None),
                Role::Primary if self.manager.version() >= 2 => self.device.set_primary_selection(None),
                Role::Primary => {}
            },
        }
        if let Some(old) = old {
            old.source.destroy();
        }
    }

    fn track(&mut self) {
        let reads = std::mem::take(&mut self.st.reads);
        let replaced = std::mem::take(&mut self.st.replaced);
        let Some(p) = &mut self.pending else { return };
        for at in reads {
            p.on_read(at);
        }
        for role in replaced {
            p.on_replaced(role);
        }
        if p.is_empty() {
            self.pending = None;
            return;
        }
        let now = Instant::now();
        let (after, read) = p.describe(now);
        if let Some(due) = p.take_due(now) {
            log::debug!(
                "restoring the previous clipboard {} ms after the chord (target read: {read})",
                after.as_millis()
            );
            self.pending = None;
            let [clip, primary] = due;
            if let Some(snap) = clip {
                self.offer(Role::Clipboard, snap, false);
            }
            if let Some(snap) = primary {
                self.offer(Role::Primary, snap, false);
            }
            let _ = self.conn.flush();
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for St {
    fn event(
        _: &mut St,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<St>,
    ) {
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for St {
    fn event(_: &mut St, _: &wl_seat::WlSeat, _: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<St>) {}
}

impl Dispatch<ZwlrDataControlManagerV1, ()> for St {
    fn event(
        _: &mut St,
        _: &ZwlrDataControlManagerV1,
        _: <ZwlrDataControlManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<St>,
    ) {
    }
}

impl Dispatch<ZwlrDataControlDeviceV1, ()> for St {
    fn event(
        st: &mut St,
        _: &ZwlrDataControlDeviceV1,
        event: zwlr_data_control_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<St>,
    ) {
        match event {
            zwlr_data_control_device_v1::Event::DataOffer { id } => {
                st.offers.insert(id.id(), Vec::new());
            }
            zwlr_data_control_device_v1::Event::Selection { id } => st.select(Role::Clipboard, id),
            zwlr_data_control_device_v1::Event::PrimarySelection { id } => st.select(Role::Primary, id),
            zwlr_data_control_device_v1::Event::Finished => st.finished = true,
            _ => {}
        }
    }

    event_created_child!(St, ZwlrDataControlDeviceV1, [
        zwlr_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ZwlrDataControlOfferV1, ()),
    ]);
}

impl St {
    fn select(&mut self, role: Role, offer: Option<ZwlrDataControlOfferV1>) {
        let other = self.selection[1 - role.index()].clone();
        if let Some(old) = self.selection[role.index()].take()
            && Some(&old) != offer.as_ref()
            && Some(&old) != other.as_ref()
        {
            self.offers.remove(&old.id());
            old.destroy();
        }
        self.selection[role.index()] = offer;
    }
}

impl Dispatch<ZwlrDataControlOfferV1, ()> for St {
    fn event(
        st: &mut St,
        offer: &ZwlrDataControlOfferV1,
        event: zwlr_data_control_offer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<St>,
    ) {
        if let zwlr_data_control_offer_v1::Event::Offer { mime_type } = event {
            st.offers.entry(offer.id()).or_default().push(mime_type);
        }
    }
}

impl Dispatch<ZwlrDataControlSourceV1, ()> for St {
    fn event(
        st: &mut St,
        source: &ZwlrDataControlSourceV1,
        event: zwlr_data_control_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<St>,
    ) {
        let Some(role) = st.owned.iter().position(|o| o.as_ref().is_some_and(|o| &o.source == source)) else {
            return;
        };
        let role = if role == 0 { Role::Clipboard } else { Role::Primary };
        match event {
            zwlr_data_control_source_v1::Event::Send { mime_type, fd } => {
                let owned = st.owned[role.index()].as_ref().expect("found above");
                if owned.transient && mime_type != SENSITIVE_MIME {
                    st.reads.push(Instant::now());
                }
                let data = owned.data.clone();
                write_async(data, mime_type, fd);
            }
            zwlr_data_control_source_v1::Event::Cancelled => {
                if let Some(owned) = st.owned[role.index()].take() {
                    owned.source.destroy();
                    if owned.transient {
                        st.replaced.push(role);
                    }
                }
            }
            _ => {}
        }
    }
}

fn write_async(data: Data, mime: String, fd: OwnedFd) {
    let _ = std::thread::Builder::new().name("vf-clipboard-send".into()).spawn(move || {
        let Some((_, bytes)) = data.iter().find(|(m, _)| *m == mime) else { return };
        let _ = rustix::fs::fcntl_setfl(&fd, rustix::fs::OFlags::empty());
        let mut file = std::fs::File::from(fd);
        let _ = file.write_all(bytes);
    });
}
