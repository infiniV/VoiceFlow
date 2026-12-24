//! A Wayland compositor for the tests: a seat, a clipboard and a keymap, nothing on any screen.

use std::collections::BTreeMap;
use std::io::Read;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::time::Duration;

use wayland_protocols_wlr::data_control::v1::server::{
    zwlr_data_control_device_v1::{self as device, ZwlrDataControlDeviceV1 as Device},
    zwlr_data_control_manager_v1::{self as manager, ZwlrDataControlManagerV1 as Manager},
    zwlr_data_control_offer_v1::{self as offer, ZwlrDataControlOfferV1 as Offer},
    zwlr_data_control_source_v1::{self as source, ZwlrDataControlSourceV1 as Source},
};
use wayland_server::protocol::wl_keyboard::{self, WlKeyboard};
use wayland_server::protocol::wl_seat::{self, WlSeat};
use wayland_server::{Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New, Resource};

/// What a client offers, by type.
pub(crate) type Selection = BTreeMap<String, Vec<u8>>;

enum Ask {
    Connect(UnixStream),
    Mimes(SyncSender<Vec<String>>),
    /// Reads the clipboard as a program would.
    Read(String, OwnedFd, SyncSender<()>),
    Copy(Selection, SyncSender<()>),
}

pub(crate) struct Compositor {
    ask: Sender<Ask>,
}

impl Compositor {
    pub fn start(clipboard: Selection) -> Compositor {
        Self::run(clipboard, None)
    }

    /// One whose seat has a keyboard with this keymap.
    pub fn with_keymap(text: &[u8]) -> Compositor {
        Self::run(Selection::new(), Some(text.to_vec()))
    }

    fn run(clipboard: Selection, keymap: Option<Vec<u8>>) -> Compositor {
        let (ask, asked) = channel();
        std::thread::spawn(move || run(clipboard, keymap, &asked));
        Compositor { ask }
    }

    pub fn connect(&self) -> UnixStream {
        let (ours, theirs) = UnixStream::pair().unwrap();
        self.ask.send(Ask::Connect(ours)).unwrap();
        theirs
    }

    pub fn mimes(&self) -> Vec<String> {
        let (tx, rx) = sync_channel(1);
        self.ask.send(Ask::Mimes(tx)).unwrap();
        rx.recv().unwrap()
    }

    pub fn paste(&self, mime: &str) -> Vec<u8> {
        let (mut read, write) = std::io::pipe().unwrap();
        let (tx, rx) = sync_channel(1);
        self.ask.send(Ask::Read(mime.into(), write.into(), tx)).unwrap();
        rx.recv().unwrap();
        let mut out = Vec::new();
        read.read_to_end(&mut out).unwrap();
        out
    }

    pub fn contents(&self) -> Selection {
        self.mimes().into_iter().map(|m| (m.clone(), self.paste(&m))).collect()
    }

    pub fn other_app_copies(&self, what: Selection) {
        let (tx, rx) = sync_channel(1);
        self.ask.send(Ask::Copy(what, tx)).unwrap();
        rx.recv().unwrap();
    }
}

enum Owner {
    Client(Source),
    OtherApp(Selection),
}

struct State {
    keymap: Option<Vec<u8>>,
    owner: Owner,
    devices: Vec<Device>,
    offered: Vec<(Source, String)>,
}

fn run(clipboard: Selection, keymap: Option<Vec<u8>>, asked: &Receiver<Ask>) {
    let mut display: Display<State> = Display::new().unwrap();
    let mut dh = display.handle();
    dh.create_global::<State, WlSeat, _>(1, ());
    dh.create_global::<State, Manager, _>(2, ());
    let mut st = State { keymap, owner: Owner::OtherApp(clipboard), devices: Vec::new(), offered: Vec::new() };
    loop {
        display.dispatch_clients(&mut st).unwrap();
        display.flush_clients().unwrap();
        match asked.recv_timeout(Duration::from_millis(1)) {
            Ok(Ask::Connect(stream)) => {
                dh.insert_client(stream, Arc::new(())).unwrap();
            }
            Ok(Ask::Mimes(tx)) => tx.send(st.mimes()).unwrap(),
            Ok(Ask::Read(mime, fd, tx)) => {
                st.read(mime, fd);
                tx.send(()).unwrap();
            }
            Ok(Ask::Copy(what, tx)) => {
                st.change(Owner::OtherApp(what), &dh);
                tx.send(()).unwrap();
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

impl State {
    fn mimes(&self) -> Vec<String> {
        match &self.owner {
            Owner::Client(s) => self.offered.iter().filter(|(o, _)| o == s).map(|(_, m)| m.clone()).collect(),
            Owner::OtherApp(what) => what.keys().cloned().collect(),
        }
    }

    fn read(&self, mime: String, fd: OwnedFd) {
        match &self.owner {
            Owner::Client(s) => s.send(mime, fd.as_fd()),
            Owner::OtherApp(what) => {
                let bytes = what.get(&mime).cloned().unwrap_or_default();
                std::thread::spawn(move || {
                    use std::io::Write;
                    std::fs::File::from(fd).write_all(&bytes).ok();
                });
            }
        }
    }

    fn change(&mut self, owner: Owner, dh: &DisplayHandle) {
        if let Owner::Client(old) = std::mem::replace(&mut self.owner, owner) {
            old.cancelled();
        }
        for d in &self.devices {
            self.announce(d, dh);
        }
    }

    fn announce(&self, d: &Device, dh: &DisplayHandle) {
        let mimes = self.mimes();
        let Some(client) = d.client().filter(|_| !mimes.is_empty()) else { return d.selection(None) };
        let o = client.create_resource::<Offer, (), State>(dh, d.version(), ()).unwrap();
        d.data_offer(&o);
        for m in mimes {
            o.offer(m);
        }
        d.selection(Some(&o));
    }
}

impl GlobalDispatch<WlSeat, ()> for State {
    fn bind(st: &mut State, _: &DisplayHandle, _: &Client, r: New<WlSeat>, _: &(), init: &mut DataInit<'_, State>) {
        let seat = init.init(r, ());
        seat.capabilities(
            st.keymap.iter().fold(wl_seat::Capability::empty(), |c, _| c | wl_seat::Capability::Keyboard),
        );
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        _: &WlSeat,
        request: wl_seat::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        if let (wl_seat::Request::GetKeyboard { id }, Some(keymap)) = (request, &st.keymap) {
            let keyboard = init.init(id, ());
            let fd = rustix::fs::memfd_create("keymap", rustix::fs::MemfdFlags::CLOEXEC).unwrap();
            let mut file = std::fs::File::from(fd);
            std::io::Write::write_all(&mut file, &[keymap, &b"\0"[..]].concat()).unwrap();
            keyboard.keymap(wl_keyboard::KeymapFormat::XkbV1, file.as_fd(), keymap.len() as u32 + 1);
        }
    }
}

impl Dispatch<WlKeyboard, ()> for State {
    fn request(
        _: &mut State,
        _: &Client,
        _: &WlKeyboard,
        _: wl_keyboard::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
    }
}

impl GlobalDispatch<Manager, ()> for State {
    fn bind(_: &mut State, _: &DisplayHandle, _: &Client, r: New<Manager>, _: &(), init: &mut DataInit<'_, State>) {
        init.init(r, ());
    }
}

impl Dispatch<Manager, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        _: &Manager,
        request: manager::Request,
        _: &(),
        dh: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        match request {
            manager::Request::CreateDataSource { id } => {
                init.init(id, ());
            }
            manager::Request::GetDataDevice { id, .. } => {
                let d = init.init(id, ());
                st.announce(&d, dh);
                st.devices.push(d);
            }
            _ => {}
        }
    }
}

impl Dispatch<Source, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        s: &Source,
        request: source::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        if let source::Request::Offer { mime_type } = request {
            st.offered.push((s.clone(), mime_type));
        }
    }
}

impl Dispatch<Device, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        _: &Device,
        request: device::Request,
        _: &(),
        dh: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        match request {
            device::Request::SetSelection { source } => {
                st.change(source.map_or(Owner::OtherApp(Selection::new()), Owner::Client), dh)
            }
            device::Request::SetPrimarySelection { .. } => panic!("PRIMARY must never be written"),
            _ => {}
        }
    }
}

impl Dispatch<Offer, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        _: &Offer,
        request: offer::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        if let offer::Request::Receive { mime_type, fd } = request {
            st.read(mime_type, fd);
        }
    }
}
