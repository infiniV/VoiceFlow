//! A compositor that hands out hotkeys the way Hyprland 0.56 and 0.57 do. No screen, no keyboard.

use super::protocol::vicinae_server::{vicinae_hotkey_manager_v1 as v_manager, vicinae_hotkey_v1 as v_hotkey};
use super::protocol::xx_server::{xx_hotkey_manager_v1 as x_manager, xx_hotkey_v1 as x_hotkey};
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use wayland_server::backend::ClientId;
use wayland_server::{Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New, Resource, WEnum};

/// A keysym and the modifiers held before it.
pub type Way = (u32, u32);

/// What this compositor offers: the version of each protocol.
#[derive(Clone, Copy, Default)]
pub struct Offers {
    pub vicinae: Option<u32>,
    pub xx: Option<u32>,
}

enum Ask {
    Connect(UnixStream),
    Key(u32, u32, bool),
    /// Lines in the settings file that use these ways, as of its latest reading.
    Lines(Vec<Way>),
    /// The next question is answered this much later, and by the lines before these.
    LinesLate(Vec<Way>, Duration),
    Asked(SyncSender<Vec<Way>>),
    Bound(SyncSender<Vec<Way>>),
    Remove,
}

pub struct Fake(Sender<(Ask, SyncSender<()>)>);

impl Fake {
    pub fn start(offers: Offers, lines: &[Way]) -> Fake {
        let (tx, rx) = channel();
        let lines = lines.to_vec();
        std::thread::spawn(move || run(offers, lines, &rx));
        Fake(tx)
    }

    /// Returns once the compositor has done it.
    fn ask(&self, a: Ask) {
        let (tx, rx) = sync_channel(1);
        self.0.send((a, tx)).unwrap();
        rx.recv().unwrap();
    }

    pub fn connect(&self) -> UnixStream {
        let (ours, theirs) = UnixStream::pair().unwrap();
        self.ask(Ask::Connect(ours));
        theirs
    }

    /// `mods` is what was held before this key changed.
    pub fn key(&self, sym: u32, mods: u32, down: bool) {
        self.ask(Ask::Key(sym, mods, down));
    }

    pub fn lines(&self, lines: &[Way]) {
        self.ask(Ask::Lines(lines.to_vec()));
    }

    /// The file changes while the next question is open.
    pub fn lines_late(&self, lines: &[Way], by: Duration) {
        self.ask(Ask::LinesLate(lines.to_vec(), by));
    }

    /// Every way a client ever asked for, in order.
    pub fn asked(&self) -> Vec<Way> {
        let (tx, rx) = sync_channel(1);
        self.ask(Ask::Asked(tx));
        rx.recv().unwrap()
    }

    pub fn bound(&self) -> Vec<Way> {
        let (tx, rx) = sync_channel(1);
        self.ask(Ask::Bound(tx));
        rx.recv().unwrap()
    }

    /// Takes every hotkey away for a reason of its own.
    pub fn remove(&self) {
        self.ask(Ask::Remove);
    }
}

#[derive(Clone, PartialEq)]
enum Object {
    Vicinae(v_hotkey::VicinaeHotkeyV1),
    Xx(x_hotkey::XxHotkeyV1),
}

struct Hotkey {
    object: Object,
    way: Way,
    held: bool,
}

struct State {
    lines: Vec<Way>,
    late: Option<(Vec<Way>, Duration)>,
    asked: Vec<Way>,
    bound: Vec<Hotkey>,
}

fn run(offers: Offers, lines: Vec<Way>, asks: &Receiver<(Ask, SyncSender<()>)>) {
    let mut display: Display<State> = Display::new().unwrap();
    let mut dh = display.handle();
    if let Some(v) = offers.vicinae {
        dh.create_global::<State, v_manager::VicinaeHotkeyManagerV1, _>(v, ());
    }
    if let Some(v) = offers.xx {
        dh.create_global::<State, x_manager::XxHotkeyManagerV1, _>(v, ());
    }
    let mut st = State { lines, late: None, asked: vec![], bound: vec![] };
    loop {
        display.dispatch_clients(&mut st).unwrap();
        display.flush_clients().unwrap();
        let (ask, done) = match asks.recv_timeout(Duration::from_millis(1)) {
            Ok(a) => a,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        // What the client sent before this counts as before.
        display.dispatch_clients(&mut st).unwrap();
        match ask {
            Ask::Connect(stream) => {
                dh.insert_client(stream, Arc::new(())).unwrap();
            }
            Ask::Key(sym, mods, down) => st.key(sym, mods, down),
            Ask::Lines(lines) => {
                st.lines = lines;
                st.revoke_taken();
            }
            Ask::LinesLate(lines, by) => st.late = Some((lines, by)),
            Ask::Asked(tx) => tx.send(st.asked.clone()).unwrap(),
            Ask::Bound(tx) => tx.send(st.bound.iter().map(|h| h.way).collect()).unwrap(),
            Ask::Remove => {
                for h in st.bound.drain(..) {
                    match h.object {
                        Object::Vicinae(o) => o.revoked(v_hotkey::RevokeReason::Removed, "removed".into()),
                        Object::Xx(o) => o.revoked("removed".into()),
                    }
                }
            }
        }
        display.flush_clients().unwrap();
        done.send(()).unwrap();
    }
}

impl State {
    /// `CHotkeyProtocol::onKey` of 0.56: a press needs the exact modifiers, a release only the same key.
    fn key(&mut self, sym: u32, mods: u32, down: bool) {
        for h in &mut self.bound {
            if h.way.0 != sym || h.held == down || (down && h.way.1 != mods) {
                continue;
            }
            h.held = down;
            match (&h.object, down) {
                (Object::Vicinae(o), true) => o.pressed(1, 1),
                (Object::Vicinae(o), false) => o.released(1, 1),
                (Object::Xx(o), true) => o.triggered(1, 1),
                (Object::Xx(o), false) => o.released(1, 1),
            }
        }
    }

    fn revoke_taken(&mut self) {
        let lines = self.lines.clone();
        self.bound.retain(|h| {
            if !lines.contains(&h.way) {
                return true;
            }
            match &h.object {
                Object::Vicinae(o) => o.revoked(v_hotkey::RevokeReason::Superseded, "taken".into()),
                Object::Xx(o) => o.revoked("taken".into()),
            }
            false
        });
    }

    fn bind(&mut self, object: Object, way: Way) {
        self.asked.push(way);
        let function_key = (0xffbe..=0xffe0).contains(&way.0);
        let permitted = function_key || way.1 & 0b1110 != 0;
        let taken = self.lines.contains(&way) || self.bound.iter().any(|h| h.way == way);
        match &object {
            Object::Vicinae(o) if !permitted => o.denied(v_hotkey::DenyReason::NotPermitted, "no".into()),
            Object::Vicinae(o) if taken => o.denied(v_hotkey::DenyReason::AlreadyBound, "taken".into()),
            Object::Vicinae(o) => o.bound(),
            Object::Xx(o) if !permitted => o.denied(x_hotkey::DenyReason::NotPermitted, "no".into()),
            Object::Xx(o) if taken => o.denied(x_hotkey::DenyReason::AlreadyBound, "taken".into()),
            Object::Xx(o) => o.bound(),
        }
        if permitted && !taken {
            self.bound.push(Hotkey { object, way, held: false });
        }
        // Nothing is sent before this returns.
        if let Some((lines, by)) = self.late.take() {
            std::thread::sleep(by);
            self.lines = lines;
        }
    }
}

impl GlobalDispatch<v_manager::VicinaeHotkeyManagerV1, ()> for State {
    fn bind(
        _: &mut State,
        _: &DisplayHandle,
        _: &Client,
        r: New<v_manager::VicinaeHotkeyManagerV1>,
        _: &(),
        init: &mut DataInit<'_, State>,
    ) {
        init.init(r, ());
    }
}

impl Dispatch<v_manager::VicinaeHotkeyManagerV1, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        _: &v_manager::VicinaeHotkeyManagerV1,
        request: v_manager::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        if let v_manager::Request::Bind { id, keysym, modifiers: WEnum::Value(mods), .. } = request {
            let o = init.init(id, ());
            st.bind(Object::Vicinae(o), (keysym, mods.bits()));
        }
    }
}

impl Dispatch<v_hotkey::VicinaeHotkeyV1, ()> for State {
    fn request(
        _: &mut State,
        _: &Client,
        _: &v_hotkey::VicinaeHotkeyV1,
        _: v_hotkey::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
    }

    fn destroyed(st: &mut State, _: ClientId, o: &v_hotkey::VicinaeHotkeyV1, _: &()) {
        st.bound.retain(|h| h.object != Object::Vicinae(o.clone()));
    }
}

impl GlobalDispatch<x_manager::XxHotkeyManagerV1, ()> for State {
    fn bind(
        _: &mut State,
        _: &DisplayHandle,
        _: &Client,
        r: New<x_manager::XxHotkeyManagerV1>,
        _: &(),
        init: &mut DataInit<'_, State>,
    ) {
        init.init(r, ());
    }
}

impl Dispatch<x_manager::XxHotkeyManagerV1, ()> for State {
    fn request(
        _: &mut State,
        _: &Client,
        _: &x_manager::XxHotkeyManagerV1,
        request: x_manager::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        if let x_manager::Request::CreateHotkey { id } = request {
            init.init(id, Mutex::new(None));
        }
    }
}

/// The trigger described so far.
type Pending = Mutex<Option<Way>>;

impl Dispatch<x_hotkey::XxHotkeyV1, Pending> for State {
    fn request(
        st: &mut State,
        _: &Client,
        o: &x_hotkey::XxHotkeyV1,
        request: x_hotkey::Request,
        pending: &Pending,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        match request {
            x_hotkey::Request::SetKeyTrigger { keysym, modifiers: WEnum::Value(mods) } => {
                *pending.lock().unwrap() = Some((keysym, mods.bits()));
            }
            x_hotkey::Request::Commit => match *pending.lock().unwrap() {
                Some(way) => st.bind(Object::Xx(o.clone()), way),
                None => o.post_error(x_hotkey::Error::NoTrigger, "commit before a trigger"),
            },
            _ => {}
        }
    }

    fn destroyed(st: &mut State, _: ClientId, o: &x_hotkey::XxHotkeyV1, _: &Pending) {
        st.bound.retain(|h| h.object != Object::Xx(o.clone()));
    }
}
