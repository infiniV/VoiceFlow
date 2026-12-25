use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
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

use crate::pipeline::{After, ClipboardSink, Hold, Read as TargetRead};
use crate::restore::Pending;

const TEXT_MIMES: [&str; 5] = ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING", "STRING", "TEXT"];
const SENSITIVE_MIME: &str = "x-kde-passwordManagerHint";
const SECRET: &[u8] = b"secret";
const SKIP_MIMES: [&str; 5] = ["TARGETS", "MULTIPLE", "TIMESTAMP", "SAVE_TARGETS", SENSITIVE_MIME];
const SNAPSHOT_TIMEOUT: Duration = Duration::from_millis(250);
const SNAPSHOT_MAX_BYTES: usize = 64 << 20;

type Data = Arc<Vec<(String, Vec<u8>)>>;
/// The clipboard's contents; `None` when it was empty.
type Snap = Option<Data>;

/// Longest wait for clipboard managers to read a new text, and how long they must be quiet after a read.
const SETTLE: Duration = Duration::from_millis(20);
const SETTLE_QUIET: Duration = Duration::from_millis(5);

/// The clipboard through `zwlr_data_control_v1`, served from a background thread that answers the target's reads and
/// restores the previous contents after them. PRIMARY is never written: compositors give it to the window under the
/// pointer, not to the focused one.
pub(crate) struct DataControlClipboard {
    handle: Mutex<Option<Handle>>,
    watch: Arc<Watch>,
    connect: Box<dyn Fn() -> Result<Connection> + Send + Sync>,
}

/// What happened to the text of the last `offer`.
#[derive(Default)]
struct Seen {
    read: Option<Instant>,
    lost: bool,
}

#[derive(Default)]
struct Watch {
    seen: Mutex<Seen>,
    changed: Condvar,
}

impl Watch {
    fn lock(&self) -> MutexGuard<'_, Seen> {
        self.seen.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn update(&self, f: impl FnOnce(&mut Seen)) {
        f(&mut self.lock());
        self.changed.notify_all();
    }

    /// Waits until `f` answers, or until `until`. `f` says when it wants to be asked again.
    fn wait<T>(&self, until: Instant, f: impl Fn(&Seen) -> std::result::Result<T, Instant>) -> Option<T> {
        let mut seen = self.lock();
        loop {
            let again = match f(&seen) {
                Ok(t) => return Some(t),
                Err(again) => again.min(until),
            };
            let now = Instant::now();
            if now >= until {
                return None;
            }
            let left = again.saturating_duration_since(now).max(Duration::from_millis(1));
            seen = self.changed.wait_timeout(seen, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
}

struct Handle {
    tx: Sender<Cmd>,
    wake: OwnedFd,
}

enum Cmd {
    Offer(String, SyncSender<Result<()>>),
    Confirm(SyncSender<Result<Hold>>),
    Finish(After),
    Copy(String, SyncSender<Result<()>>),
}

impl DataControlClipboard {
    pub fn new() -> DataControlClipboard {
        DataControlClipboard {
            handle: Mutex::new(None),
            watch: Arc::default(),
            connect: Box::new(|| Connection::connect_to_env().context("no Wayland display")),
        }
    }

    fn send(&self, make: impl Fn() -> Cmd) -> Result<()> {
        let mut guard = self.handle.lock().unwrap_or_else(|e| e.into_inner());
        for _ in 0..2 {
            let handle = match guard.take() {
                Some(h) => h,
                None => spawn((self.connect)()?, self.watch.clone())?,
            };
            if handle.tx.send(make()).is_ok() {
                let _ = rustix::io::write(&handle.wake, &[1]);
                *guard = Some(handle);
                return Ok(());
            }
        }
        Err(anyhow!("clipboard thread exited"))
    }

    fn ask<T>(&self, make: impl Fn(SyncSender<Result<T>>) -> Cmd) -> Result<T> {
        let (reply, rx) = mpsc::sync_channel(1);
        self.send(|| make(reply.clone()))?;
        drop(reply);
        rx.recv_timeout(Duration::from_secs(2)).context("clipboard thread did not answer")?
    }
}

impl ClipboardSink for DataControlClipboard {
    fn offer(&self, text: &str) -> Result<()> {
        self.ask(|reply| Cmd::Offer(text.to_owned(), reply))
    }

    fn confirm(&self) -> Hold {
        self.watch.wait(Instant::now() + SETTLE, |seen| match seen.read {
            _ if seen.lost => Ok(()),
            Some(read) if read.elapsed() >= SETTLE_QUIET => Ok(()),
            Some(read) => Err(read + SETTLE_QUIET),
            None => Err(Instant::now() + SETTLE),
        });
        self.ask(Cmd::Confirm).unwrap_or_else(|e| {
            log::warn!("asking who holds the clipboard: {e:#}");
            Hold::Lost
        })
    }

    fn wait_read(&self, since: Instant, cap: Duration) -> TargetRead {
        let seen = self.watch.wait(since + cap, |seen| match seen.read {
            Some(read) if read >= since => Ok(TargetRead::Seen { by: None }),
            _ if seen.lost => Ok(TargetRead::Lost),
            _ => Err(since + cap),
        });
        seen.unwrap_or(TargetRead::Never)
    }

    fn finish(&self, after: After) {
        if let Err(e) = self.send(|| Cmd::Finish(after.clone())) {
            log::warn!("restoring the clipboard: {e:#}");
        }
    }

    fn copy(&self, text: &str) -> Result<()> {
        self.ask(|reply| Cmd::Copy(text.to_owned(), reply))
    }
}

fn spawn(conn: Connection, watch: Arc<Watch>) -> Result<Handle> {
    let (wake_r, wake_w) = pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK)?;
    let (tx, rx) = mpsc::channel();
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    std::thread::Builder::new().name("vf-clipboard".into()).spawn(move || {
        let server = match Server::connect(conn, watch) {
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
    selection: Option<ZwlrDataControlOfferV1>,
    owned: Option<Owned>,
    /// What we had on the clipboard when another client took it over.
    lost: Option<Data>,
    watch: Arc<Watch>,
    finished: bool,
}

struct Server {
    conn: Connection,
    queue: EventQueue<St>,
    qh: QueueHandle<St>,
    manager: ZwlrDataControlManagerV1,
    device: ZwlrDataControlDeviceV1,
    st: St,
    /// What was there before the first `offer`, until the paste ends.
    before: Option<Snap>,
    /// Waits for the target to stop reading.
    pending: Option<Pending<Snap>>,
}

impl Server {
    fn connect(conn: Connection, watch: Arc<Watch>) -> Result<Server> {
        let (globals, mut queue) = registry_queue_init::<St>(&conn)?;
        let qh = queue.handle();
        let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=9, ()).context("no wl_seat")?;
        let manager: ZwlrDataControlManagerV1 =
            globals.bind(&qh, 1..=1, ()).context("compositor lacks zwlr_data_control_manager_v1")?;
        let device = manager.get_data_device(&seat, &qh, ());
        let mut st = St { watch, ..Default::default() };
        queue.roundtrip(&mut st)?;
        Ok(Server { conn, queue, qh, manager, device, st, before: None, pending: None })
    }

    fn run(mut self, rx: Receiver<Cmd>, wake: OwnedFd) -> Result<()> {
        loop {
            let timeout = self.pending.as_ref().map(|p| {
                let left = p.deadline().saturating_duration_since(Instant::now());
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
            Cmd::Offer(text, reply) => {
                let _ = reply.send(self.offer_text(text));
            }
            Cmd::Confirm(reply) => {
                let _ = reply.send(self.confirm());
            }
            Cmd::Copy(text, reply) => {
                (self.before, self.pending) = (None, None);
                self.set(Some(text_data(&text, false)), false);
                let _ = reply.send(self.sync());
            }
            Cmd::Finish(after) => {
                let next = match (self.before.take(), after) {
                    (_, After::Text(text)) => Some(text_data(&text, false)),
                    (Some(before), After::Before) => before,
                    (None, After::Before) => return,
                };
                let read = self.st.watch.lock().read;
                self.pending = Some(Pending::new(next, Instant::now(), read));
            }
        }
    }

    /// After this every event the compositor had sent before is handled.
    fn sync(&mut self) -> Result<()> {
        self.queue.roundtrip(&mut self.st)?;
        Ok(())
    }

    fn offer_text(&mut self, text: String) -> Result<()> {
        self.sync()?;
        if self.before.is_none() {
            let transient = self.st.owned.as_ref().is_some_and(|o| o.transient);
            self.before = Some(match self.pending.take() {
                // The last paste is still waiting to restore.
                Some(p) if transient => p.into_next(),
                _ => self.snapshot(),
            });
        }
        self.pending = None;
        self.st.watch.update(|seen| *seen = Seen::default());
        self.set(Some(text_data(&text, true)), true);
        self.sync()
    }

    /// A clipboard manager may have taken the text over; then a paste still gives it, and nobody tells us.
    fn confirm(&mut self) -> Result<Hold> {
        let Some(text) = self.st.owned.as_ref().map(|o| o.data.clone()).or_else(|| self.st.lost.clone()) else {
            return Ok(Hold::Lost);
        };
        self.sync()?;
        if self.st.owned.is_some() {
            return Ok(Hold::Ours);
        }
        let now = self.snapshot().unwrap_or_default();
        let same = TEXT_MIMES.iter().find_map(|m| now.iter().find(|(mime, _)| mime == m));
        Ok(if same.is_some_and(|(_, bytes)| *bytes == text[0].1) { Hold::Blind } else { Hold::Lost })
    }

    fn snapshot(&mut self) -> Snap {
        if let Some(owned) = &self.st.owned {
            return Some(owned.data.clone());
        }
        let offer = self.st.selection.clone()?;
        let mimes = self.st.offers.get(&offer.id()).cloned().unwrap_or_default();
        match self.read_offer(&offer, &mimes) {
            Ok(mut data) if !data.is_empty() => {
                // A password from a password manager stays marked as one.
                if mimes.iter().any(|m| m == SENSITIVE_MIME) {
                    data.push((SENSITIVE_MIME.into(), SECRET.into()));
                }
                Some(Arc::new(data))
            }
            Ok(_) => None,
            Err(e) => {
                log::warn!("could not read the previous clipboard: {e:#}");
                None
            }
        }
    }

    fn read_offer(&self, offer: &ZwlrDataControlOfferV1, mimes: &[String]) -> Result<Vec<(String, Vec<u8>)>> {
        let mut readers = Vec::new();
        let mut writers = Vec::new();
        for mime in mimes.iter().filter(|m| !SKIP_MIMES.contains(&m.as_str())).take(32) {
            // Only our end may not block: a program that just writes would stop at the first full pipe, and what comes
            // back later would be the first 64 KiB of an image.
            let (r, w) = pipe_with(PipeFlags::CLOEXEC)?;
            rustix::fs::fcntl_setfl(&r, rustix::fs::OFlags::NONBLOCK)?;
            offer.receive(mime.clone(), w.as_fd());
            readers.push((mime.clone(), r, Vec::new(), false));
            writers.push(w);
        }
        self.conn.flush()?;
        drop(writers);
        let deadline = Instant::now() + SNAPSHOT_TIMEOUT;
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

    fn set(&mut self, data: Snap, transient: bool) {
        let old = self.st.owned.take();
        self.st.lost = None;
        match data {
            Some(data) => {
                let source = self.manager.create_data_source(&self.qh, ());
                for (mime, _) in data.iter() {
                    source.offer(mime.clone());
                }
                self.device.set_selection(Some(&source));
                self.st.owned = Some(Owned { source, data, transient });
            }
            None => self.device.set_selection(None),
        }
        if let Some(old) = old {
            old.source.destroy();
        }
    }

    /// Restores once the target has stopped reading, unless another app has copied something meanwhile.
    fn track(&mut self) {
        let Some(p) = &mut self.pending else { return };
        if self.st.owned.is_none() {
            self.pending = None;
            return;
        }
        if let Some(read) = self.st.watch.lock().read {
            p.on_read(read);
        }
        if Instant::now() >= p.deadline()
            && let Some(p) = self.pending.take()
        {
            self.set(p.into_next(), false);
            let _ = self.conn.flush();
        }
    }
}

fn text_data(text: &str, sensitive: bool) -> Data {
    let mut data: Vec<(String, Vec<u8>)> =
        TEXT_MIMES.iter().map(|m| (m.to_string(), text.as_bytes().to_vec())).collect();
    if sensitive {
        data.push((SENSITIVE_MIME.into(), SECRET.into()));
    }
    Arc::new(data)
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
            zwlr_data_control_device_v1::Event::Selection { id } => st.select(id),
            zwlr_data_control_device_v1::Event::Finished => st.finished = true,
            _ => {}
        }
    }

    event_created_child!(St, ZwlrDataControlDeviceV1, [
        zwlr_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ZwlrDataControlOfferV1, ()),
    ]);
}

impl St {
    fn select(&mut self, offer: Option<ZwlrDataControlOfferV1>) {
        if let Some(old) = std::mem::replace(&mut self.selection, offer) {
            self.offers.remove(&old.id());
            old.destroy();
        }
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
        let Some(owned) = st.owned.as_ref().filter(|o| &o.source == source) else { return };
        match event {
            zwlr_data_control_source_v1::Event::Send { mime_type, fd } => {
                if owned.transient && mime_type != SENSITIVE_MIME {
                    st.watch.update(|seen| seen.read = Some(Instant::now()));
                }
                write_async(owned.data.clone(), mime_type, fd);
            }
            zwlr_data_control_source_v1::Event::Cancelled => {
                owned.source.destroy();
                st.lost = st.owned.take().map(|o| o.data);
                st.watch.update(|seen| seen.lost = true);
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

#[cfg(test)]
mod tests {
    use super::super::compositor::{Compositor, Selection};
    use super::*;

    const TEXT: &str = TEXT_MIMES[0];

    fn with(before: Selection) -> (Compositor, DataControlClipboard) {
        let c = Compositor::start(before);
        let socket = c.connect();
        let clip = DataControlClipboard {
            handle: Mutex::new(None),
            watch: Arc::default(),
            connect: Box::new(move || Ok(Connection::from_socket(socket.try_clone()?)?)),
        };
        (c, clip)
    }

    fn selection(entries: &[(&str, &[u8])]) -> Selection {
        entries.iter().map(|(m, b)| (m.to_string(), b.to_vec())).collect()
    }

    fn text(s: &str) -> Selection {
        selection(&[(TEXT, s.as_bytes())])
    }

    #[track_caller]
    fn comes_back(c: &Compositor, want: &Selection) {
        let end = Instant::now() + Duration::from_secs(5);
        while c.contents() != *want {
            let sizes: Vec<_> = c.contents().into_iter().map(|(mime, bytes)| (mime, bytes.len())).collect();
            assert!(Instant::now() < end, "the clipboard has {sizes:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_read_after_the_keys_counts_and_an_image_comes_back_after_it() {
        let image = selection(&[("image/png", &[7; 300_000]), ("text/html", b"<img>")]);
        let (c, clip) = with(image.clone());
        clip.offer("hello").unwrap();
        assert_eq!(clip.confirm(), Hold::Ours);
        assert!(c.mimes().contains(&SENSITIVE_MIME.to_string()));
        let keys = Instant::now();
        assert_eq!(c.paste(TEXT), b"hello");
        assert_eq!(clip.wait_read(keys, Duration::from_secs(5)), TargetRead::Seen { by: None });
        clip.finish(After::Before);
        comes_back(&c, &image);
    }

    #[test]
    fn a_manager_that_reads_before_the_keys_does_not_count() {
        let (c, clip) = with(text("before"));
        clip.offer("hello").unwrap();
        assert_eq!(c.paste(TEXT), b"hello");
        assert_eq!(clip.confirm(), Hold::Ours);
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(clip.wait_read(Instant::now(), Duration::from_millis(100)), TargetRead::Never);
        clip.copy("hello").unwrap();
        std::thread::sleep(crate::restore::RESTORE_CAP + READ_SLACK);
        assert_eq!(c.paste(TEXT), b"hello", "nothing is restored over a text that did not land");
        assert!(!c.mimes().contains(&SENSITIVE_MIME.to_string()));
    }

    const READ_SLACK: Duration = Duration::from_millis(200);

    #[test]
    fn another_app_that_copies_is_noticed_and_keeps_its_text() {
        let (c, clip) = with(text("before"));
        clip.offer("hello").unwrap();
        c.other_app_copies(text("newer"));
        assert_eq!(clip.confirm(), Hold::Lost);

        clip.copy("hello").unwrap();
        clip.offer("again").unwrap();
        assert_eq!(clip.confirm(), Hold::Ours);
        let keys = Instant::now();
        c.other_app_copies(text("newer"));
        assert_eq!(clip.wait_read(keys, Duration::from_secs(5)), TargetRead::Lost);
        clip.finish(After::Before);
        std::thread::sleep(READ_SLACK);
        assert_eq!(c.contents(), text("newer"));
    }

    #[test]
    fn a_manager_that_takes_over_the_same_text_leaves_us_blind() {
        let (c, clip) = with(text("before"));
        clip.offer("hello").unwrap();
        c.other_app_copies(text("hello"));
        assert_eq!(clip.confirm(), Hold::Blind);
    }

    #[test]
    fn parts_of_one_text_remember_what_was_there_before_the_first() {
        let (c, clip) = with(text("before"));
        for part in ["one ", "two ", "three"] {
            clip.offer(part).unwrap();
            assert_eq!(clip.confirm(), Hold::Ours);
            let keys = Instant::now();
            assert_eq!(c.paste(TEXT), part.as_bytes());
            assert_eq!(clip.wait_read(keys, Duration::from_secs(5)), TargetRead::Seen { by: None });
        }
        clip.finish(After::Before);
        // The next dictation starts before the restore.
        clip.offer("next").unwrap();
        assert_eq!(c.paste(TEXT), b"next");
        clip.finish(After::Before);
        comes_back(&c, &text("before"));
    }

    #[test]
    fn a_password_that_was_there_stays_marked_as_one() {
        let secret = selection(&[(TEXT, b"hunter2"), (SENSITIVE_MIME, SECRET)]);
        let (c, clip) = with(secret.clone());
        clip.offer("hello").unwrap();
        c.paste(TEXT);
        clip.finish(After::Before);
        comes_back(&c, &secret);
    }

    #[test]
    fn an_empty_clipboard_is_empty_again() {
        let (c, clip) = with(Selection::new());
        clip.offer("hello").unwrap();
        c.paste(TEXT);
        clip.finish(After::Before);
        comes_back(&c, &Selection::new());
    }
}
