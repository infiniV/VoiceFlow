//! The paste keys through the desktop itself, for systems without the uinput rule: GNOME and KDE press keys for a
//! program the user has agreed to (the RemoteDesktop portal). They ask with a window of their own, once: the answer is
//! kept as a token, and every use of the token gives a new one.
//!
//! A paste never asks. Without a token it fails at once, and the text stays on the clipboard; only
//! [`Injector::ask`], behind a button of the app, opens the desktop's window.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{Context, bail, ensure};
use ashpd::AppID;
use ashpd::desktop::remote_desktop::{DeviceType, KeyState, RemoteDesktop, SelectDevicesOptions};
use ashpd::desktop::{PersistMode, Session};
use futures_util::StreamExt;
use vf_core::{InjectMethod, PasteChord, Result};
use zbus::Connection;

use super::bus::{self, Bus};
use super::keys::{Key, chord_keys};
use super::layout::{Found, Look};
use crate::PasteMemory;
use crate::pipeline::{Injector, NOT_ALLOWED, Said};

/// How long the user may take to answer the desktop's question.
const ASK_CAP: Duration = Duration::from_secs(120);
/// With a token the desktop answers at once. If it takes longer it has refused the token and is asking again.
const RESTORE_CAP: Duration = Duration::from_secs(3);
/// How long the desktop stays asked after a paste. While it is, GNOME shows its sharing sign.
const LINGER: Duration = Duration::from_secs(30);
/// For one press or release.
const KEY_CAP: Duration = Duration::from_millis(500);

/// A connection of our own. When it closes, the desktop lets go of every key we hold and takes its question away.
struct Line(Connection);

impl Drop for Line {
    fn drop(&mut self) {
        let conn = self.0.clone();
        bus::spawn(async move { drop(conn.close().await) });
    }
}

/// The desktop has agreed, and takes keys until this is dropped.
struct Live {
    desk: RemoteDesktop,
    session: Arc<Session<RemoteDesktop>>,
    closed: Arc<AtomicBool>,
    /// The next start needs no question.
    kept: bool,
    _line: Line,
}

impl Live {
    async fn key(&self, key: Press, down: bool) -> Result<()> {
        let state = if down { KeyState::Pressed } else { KeyState::Released };
        let press = async {
            match key {
                Press::Code(code) => {
                    self.desk.notify_keyboard_keycode(&self.session, code, state, Default::default()).await
                }
                Press::Sym(sym) => {
                    self.desk.notify_keyboard_keysym(&self.session, sym, state, Default::default()).await
                }
            }
        };
        tokio::time::timeout(KEY_CAP, press).await.context("no answer to a key")??;
        Ok(())
    }

    /// Presses `keys` in order and releases them in reverse. After an error, those that may be down are released too.
    async fn tap(&self, keys: &[Press]) -> Result<()> {
        let mut down = Vec::new();
        let mut result = Ok(());
        for &key in keys {
            down.push(key);
            result = self.key(key, true).await;
            if result.is_err() {
                break;
            }
        }
        for key in down.into_iter().rev() {
            result = result.and(self.key(key, false).await);
        }
        result
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Press {
    /// An evdev code.
    Code(i32),
    /// A keysym, which the desktop looks up in the layout that is on. It drops one that is not there.
    Sym(i32),
}

fn press(key: Key, found: &Found) -> Press {
    match found {
        Found::Codes(codes) => Press::Code(codes.of(key).into()),
        Found::Depends => Press::Sym(match key {
            Key::Ctrl => 0xffe3,
            Key::Shift => 0xffe1,
            Key::V => 0x76,
            Key::Insert => 0xff63,
        }),
    }
}

#[derive(Default)]
struct State {
    live: Option<Arc<Live>>,
    last_used: Option<Instant>,
}

pub(crate) struct Remote {
    bus: Bus,
    memory: Arc<dyn PasteMemory>,
    look: Look,
    state: Arc<Mutex<State>>,
    /// One question at a time.
    asking: Mutex<()>,
    /// How often the permission was given back. Held while an answer is kept, so that one is kept before that or never.
    forgotten: Mutex<u32>,
    ask_cap: Duration,
    linger: Duration,
}

impl Remote {
    pub fn new(bus: Bus, memory: Arc<dyn PasteMemory>, look: Look) -> Remote {
        Remote {
            bus,
            memory,
            look,
            state: Arc::default(),
            asking: Mutex::new(()),
            forgotten: Mutex::new(0),
            ask_cap: ASK_CAP,
            linger: LINGER,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn forgotten(&self) -> MutexGuard<'_, u32> {
        self.forgotten.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The session, if the user or the desktop has not ended it.
    fn live(&self) -> Option<Arc<Live>> {
        let mut state = self.state();
        if state.live.as_ref().is_some_and(|l| l.closed.load(Ordering::Acquire)) {
            state.live = None;
        }
        state.live.clone()
    }

    /// Starts a session. `Ok(false)`: the user said no, or nothing, or the permission was given back meanwhile: `before`
    /// is [`Remote::forgotten`] from before the token was read.
    fn open(&self, before: u32, token: Option<String>, cap: Duration) -> Result<bool> {
        let had_token = token.is_some();
        let spent = Arc::new(AtomicBool::new(false));
        let opened = bus::wait(cap, open(self.bus.clone(), token, spent.clone()));
        let spent = spent.load(Ordering::Acquire);
        match opened {
            Ok(Some((live, token))) => {
                let forgotten = self.forgotten();
                if *forgotten != before {
                    return Ok(false);
                }
                {
                    let mut state = self.state();
                    state.live = Some(Arc::new(live));
                    state.last_used = Some(Instant::now());
                }
                self.memory.keep(token.as_deref());
                drop(forgotten);
                self.close_when_idle();
                Ok(true)
            }
            // A token works once, whatever came of it.
            no => {
                if had_token && spent {
                    let forgotten = self.forgotten();
                    if *forgotten == before {
                        self.memory.keep(None);
                    }
                }
                match no {
                    Err(e) if !spent => Err(e),
                    Err(e) => {
                        log::info!("the desktop's question about pasting: {e:#}");
                        Ok(false)
                    }
                    _ => Ok(false),
                }
            }
        }
    }

    fn close_when_idle(&self) {
        let (state, linger) = (Arc::downgrade(&self.state), self.linger);
        bus::spawn(async move {
            loop {
                let left = {
                    let Some(state) = state.upgrade() else { return };
                    let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
                    // One that cannot be started again without a question stays.
                    let Some(true) = state.live.as_ref().map(|l| l.kept) else { return };
                    let left = linger.saturating_sub(state.last_used.map_or(linger, |t| t.elapsed()));
                    if left.is_zero() {
                        state.live = None;
                        return;
                    }
                    left
                };
                tokio::time::sleep(left).await;
            }
        });
    }
}

/// `spent` becomes true once the desktop has the token. `None`: the answer was no.
async fn open(bus: Bus, token: Option<String>, spent: Arc<AtomicBool>) -> Result<Option<(Live, Option<String>)>> {
    let line = Line(bus.connect().await?);
    // Newer desktops know a program outside a sandbox only by this, and only if its menu entry is installed. The others
    // go on without a name.
    let me = vf_core::Profile::current().app_id.parse::<AppID>()?;
    if let Err(e) = ashpd::register_host_app_with_connection(line.0.clone(), me).await {
        log::info!("the desktop does not know the app by name: {e}");
    }
    let desk = RemoteDesktop::with_connection(line.0.clone()).await?;
    let session = Arc::new(desk.create_session(Default::default()).await?);
    let closed = Arc::new(AtomicBool::new(false));
    {
        let (session, closed) = (session.clone(), closed.clone());
        // Ends with the connection.
        bus::spawn(async move {
            if let Ok(mut signals) = session.receive_closed().await {
                signals.next().await;
            }
            closed.store(true, Ordering::Release);
        });
    }
    let devices = SelectDevicesOptions::default()
        .set_devices(DeviceType::KEYBOARD)
        .set_persist_mode(PersistMode::ExplicitlyRevoked)
        .set_restore_token(token.as_deref());
    desk.select_devices(&session, devices).await?.response()?;
    spent.store(true, Ordering::Release);
    let answer = match desk.start(&session, None, Default::default()).await?.response() {
        Ok(answer) => answer,
        Err(ashpd::Error::Response(_)) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if !answer.devices().contains(DeviceType::KEYBOARD) {
        return Ok(None);
    }
    let token = answer.restore_token().filter(|t| !t.is_empty()).map(str::to_owned);
    Ok(Some((Live { desk, session, closed, kept: token.is_some(), _line: line }, token)))
}

impl Injector for Remote {
    fn method(&self) -> InjectMethod {
        InjectMethod::RemoteDesktop
    }

    fn allowed(&self) -> bool {
        self.live().is_some() || self.memory.token().is_some()
    }

    fn ask(&self) -> Result<bool> {
        let Ok(_one) = self.asking.try_lock() else { bail!("already asking") };
        if self.live().is_some() {
            return Ok(true);
        }
        let before = *self.forgotten();
        self.open(before, self.memory.token(), self.ask_cap)
    }

    fn forget(&self) {
        let mut forgotten = self.forgotten();
        *forgotten += 1;
        self.state().live = None;
    }

    fn get_ready(&self) -> Result<()> {
        if self.live().is_some() {
            self.state().last_used = Some(Instant::now());
            return Ok(());
        }
        let before = *self.forgotten();
        let Some(token) = self.memory.token() else { bail!(Said(NOT_ALLOWED)) };
        ensure!(self.open(before, Some(token), RESTORE_CAP)?, Said(NOT_ALLOWED));
        Ok(())
    }

    fn paste(&self, chord: PasteChord) -> Result<()> {
        let before = *self.forgotten();
        self.get_ready()?;
        let found = (self.look)()?;
        let (mods, key) = chord_keys(chord);
        let keys: Vec<Press> = mods.iter().chain([&key]).map(|&k| press(k, &found)).collect();
        // Out of the state while it presses: whatever goes wrong, a session that may hold a key is not kept.
        let live = self.state().live.take().context("the session ended")?;
        let pressing = live.clone();
        bus::wait(KEY_CAP * 8, async move { pressing.tap(&keys).await })?;
        {
            let forgotten = self.forgotten();
            if *forgotten != before {
                return Ok(());
            }
            let mut state = self.state();
            state.live = Some(live);
            state.last_used = Some(Instant::now());
        }
        // The one that was waiting may have looked while the session was out.
        self.close_when_idle();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::bus::testing::Private;
    use super::super::layout::Codes;
    use super::*;
    use std::collections::HashMap;
    use zbus::message::Header;
    use zbus::names::BusName;
    use zbus::{ObjectPath, OwnedObjectPath, OwnedVariant, Variant};

    const DESKTOP: &str = "/org/freedesktop/portal/desktop";

    type Options = HashMap<String, OwnedVariant>;

    /// What the user does with the desktop's window.
    #[derive(Clone, Copy, PartialEq)]
    enum User {
        Allows,
        /// Allows, after a while.
        AllowsLate,
        /// Allows, but unticks the keyboard.
        AllowsNoKeyboard,
        Denies,
        Waits,
    }

    struct Seen {
        user: User,
        /// Good for the next start. `None`: the desktop keeps no answers.
        token: Option<u32>,
        keeps: bool,
        /// Tokens as they came in.
        offered: Vec<Option<String>>,
        questions: usize,
        keys: Vec<(Press, bool)>,
        /// Ends the session after so many key events.
        ends_after: Option<usize>,
        open: Option<String>,
    }

    #[derive(Clone)]
    struct Portal(Arc<Mutex<Seen>>);

    impl Portal {
        async fn answer(
            conn: &Connection,
            header: &Header<'_>,
            options: &Options,
            code: u32,
            results: Options,
        ) -> OwnedObjectPath {
            let to = header.sender().unwrap().to_owned();
            let path = handle("request", &to, options, "handle_token");
            let iface = "org.freedesktop.portal.Request";
            conn.emit_signal(Some(BusName::from(to)), &path, iface, "Response", &(code, results)).await.unwrap();
            path
        }

        async fn key(
            &self,
            conn: &Connection,
            session: ObjectPath<'_>,
            key: Press,
            state: u32,
        ) -> zbus::fdo::Result<()> {
            let ends = {
                let mut seen = self.0.lock().unwrap();
                if seen.open.as_deref() != Some(session.as_str()) {
                    return Err(zbus::fdo::Error::AccessDenied("Invalid session".into()));
                }
                seen.keys.push((key, state == 1));
                let ends = seen.ends_after == Some(seen.keys.len());
                if ends {
                    (seen.open, seen.ends_after) = (None, None);
                }
                ends
            };
            if ends {
                let to = None::<BusName<'_>>;
                let details = Options::new();
                conn.emit_signal(to, &session, "org.freedesktop.portal.Session", "Closed", &(details,)).await.unwrap();
            }
            Ok(())
        }
    }

    fn handle(kind: &str, sender: &str, options: &Options, token: &str) -> OwnedObjectPath {
        let sender = sender.trim_start_matches(':').replace('.', "_");
        let token: &str = options[token].downcast_ref().unwrap();
        ObjectPath::try_from(format!("{DESKTOP}/{kind}/{sender}/{token}")).unwrap().into()
    }

    fn owned<'a>(v: impl Into<Variant<'a>>) -> OwnedVariant {
        OwnedVariant::try_from(v.into()).unwrap()
    }

    #[zbus::interface(name = "org.freedesktop.portal.RemoteDesktop")]
    impl Portal {
        async fn create_session(
            &self,
            options: Options,
            #[zbus(connection)] conn: &Connection,
            #[zbus(header)] header: Header<'_>,
        ) -> OwnedObjectPath {
            let session = handle("session", header.sender().unwrap(), &options, "session_handle_token");
            let results = Options::from([("session_handle".into(), owned(session.as_str()))]);
            Self::answer(conn, &header, &options, 0, results).await
        }

        async fn select_devices(
            &self,
            _session: ObjectPath<'_>,
            options: Options,
            #[zbus(connection)] conn: &Connection,
            #[zbus(header)] header: Header<'_>,
        ) -> OwnedObjectPath {
            let number = |name: &str| u32::try_from(&*options[name]).unwrap();
            assert_eq!((number("types"), number("persist_mode")), (1, 2), "a keyboard only, until revoked");
            let token = options.get("restore_token").map(|t| t.downcast_ref::<&str>().unwrap().to_owned());
            self.0.lock().unwrap().offered.push(token);
            Self::answer(conn, &header, &options, 0, Options::new()).await
        }

        async fn start(
            &self,
            session: ObjectPath<'_>,
            _parent: &str,
            options: Options,
            #[zbus(connection)] conn: &Connection,
            #[zbus(header)] header: Header<'_>,
        ) -> OwnedObjectPath {
            let late = self.0.lock().unwrap().user == User::AllowsLate;
            if late {
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
            let (code, results) = {
                let mut seen = self.0.lock().unwrap();
                let good = seen.token.take().map(|t| format!("token-{t}"));
                let offered = seen.offered.last().cloned().flatten();
                let user = if good.is_some() && good == offered {
                    User::Allows
                } else {
                    seen.questions += 1;
                    seen.user
                };
                match user {
                    User::Waits => return handle("request", header.sender().unwrap(), &options, "handle_token"),
                    User::Denies => (1, Options::new()),
                    User::Allows | User::AllowsLate | User::AllowsNoKeyboard => {
                        seen.open = Some(session.to_string());
                        let devices: u32 = if user == User::AllowsNoKeyboard { 0 } else { 1 };
                        let mut results = Options::from([("devices".into(), owned(devices))]);
                        if seen.keeps {
                            let next = seen.offered.len() as u32;
                            seen.token = Some(next);
                            results.insert("restore_token".into(), owned(format!("token-{next}")));
                        }
                        (0, results)
                    }
                }
            };
            Self::answer(conn, &header, &options, code, results).await
        }

        async fn notify_keyboard_keycode(
            &self,
            session: ObjectPath<'_>,
            _options: Options,
            code: i32,
            state: u32,
            #[zbus(connection)] conn: &Connection,
        ) -> zbus::fdo::Result<()> {
            self.key(conn, session, Press::Code(code), state).await
        }

        async fn notify_keyboard_keysym(
            &self,
            session: ObjectPath<'_>,
            _options: Options,
            sym: i32,
            state: u32,
            #[zbus(connection)] conn: &Connection,
        ) -> zbus::fdo::Result<()> {
            self.key(conn, session, Press::Sym(sym), state).await
        }

        #[zbus(property)]
        fn available_device_types(&self) -> u32 {
            3
        }

        #[zbus(property, name = "version")]
        fn version(&self) -> u32 {
            2
        }
    }

    #[derive(Default)]
    struct Kept(Mutex<Option<String>>);

    impl PasteMemory for Kept {
        fn token(&self) -> Option<String> {
            self.0.lock().unwrap().clone()
        }
        fn keep(&self, token: Option<&str>) {
            *self.0.lock().unwrap() = token.map(str::to_owned);
        }
    }

    /// A desktop on a bus of its own.
    struct World {
        seen: Arc<Mutex<Seen>>,
        kept: Arc<Kept>,
        private: Private,
        _portal: Connection,
    }

    impl World {
        fn new(user: User) -> World {
            let private = Private::start();
            let seen = Arc::new(Mutex::new(Seen {
                user,
                token: None,
                keeps: true,
                offered: vec![],
                questions: 0,
                keys: vec![],
                ends_after: None,
                open: None,
            }));
            let (address, portal) = (private.bus.0.clone().unwrap(), Portal(seen.clone()));
            let _portal = bus::wait(Duration::from_secs(5), async move {
                let on = zbus::connection::Builder::address(address.as_str());
                Ok(on.serve_at(DESKTOP, portal).name("org.freedesktop.portal.Desktop").build().await?)
            })
            .unwrap();
            World { seen, kept: Arc::default(), private, _portal }
        }

        /// The app, started now. A second one is the app after a restart.
        fn app(&self) -> Remote {
            self.app_with(|| Ok(Found::Codes(Codes::US)))
        }

        fn app_with(&self, look: fn() -> Result<Found>) -> Remote {
            let ask_cap = Duration::from_millis(700);
            Remote { ask_cap, ..Remote::new(self.private.bus.clone(), self.kept.clone(), Arc::new(look)) }
        }

        fn seen(&self) -> MutexGuard<'_, Seen> {
            self.seen.lock().unwrap()
        }
    }

    const CTRL_V: [(Press, bool); 4] =
        [(Press::Code(29), true), (Press::Code(47), true), (Press::Code(47), false), (Press::Code(29), false)];

    #[track_caller]
    fn not_allowed(r: Result<()>) {
        assert_eq!(r.unwrap_err().downcast_ref::<Said>().map(|s| s.0), Some(NOT_ALLOWED));
    }

    #[test]
    fn once_allowed_it_pastes_also_after_a_restart_and_asks_no_more() {
        let w = World::new(User::Allows);
        let app = w.app();
        assert!(!app.allowed());
        not_allowed(app.get_ready());
        assert_eq!(w.seen().questions, 0, "a paste never asks");
        assert!(app.ask().unwrap() && app.allowed());
        app.paste(PasteChord::CtrlV).unwrap();
        assert_eq!(w.seen().keys, CTRL_V);
        drop(app);
        for restarts in 2..4 {
            let app = w.app();
            assert!(app.allowed());
            app.paste(PasteChord::CtrlV).unwrap();
            assert_eq!(w.seen().keys.len(), 4 * restarts);
        }
        let seen = w.seen();
        assert_eq!(seen.questions, 1);
        assert_eq!(seen.offered, [None, Some("token-1".into()), Some("token-2".into())], "every token works once");
    }

    #[test]
    fn a_no_is_no() {
        for user in [User::Denies, User::AllowsNoKeyboard, User::Waits] {
            let w = World::new(user);
            let app = w.app();
            assert!(!app.ask().unwrap());
            assert!(!app.allowed());
            not_allowed(app.paste(PasteChord::CtrlV));
            let seen = w.seen();
            assert_eq!((seen.questions, seen.keys.len()), (1, 0));
        }
    }

    #[test]
    fn a_token_the_desktop_no_longer_takes_is_forgotten() {
        let w = World::new(User::Waits);
        w.kept.keep(Some("token-from-last-year"));
        let app = w.app();
        let start = Instant::now();
        not_allowed(app.get_ready());
        assert!(start.elapsed() < RESTORE_CAP + Duration::from_secs(1), "the user is waiting for the text");
        assert!(!app.allowed());
        not_allowed(app.get_ready());
        assert_eq!(w.seen().questions, 1, "and no second question");
    }

    #[test]
    fn a_permission_given_back_is_gone_at_once() {
        let w = World::new(User::Allows);
        let app = w.app();
        assert!(app.ask().unwrap() && app.live().is_some());
        app.forget();
        w.kept.keep(None);
        assert!(!app.allowed(), "the open session went too");
        not_allowed(app.paste(PasteChord::CtrlV));
        assert!(w.seen().keys.is_empty());
        assert!(app.ask().unwrap() && app.allowed(), "the user can agree again");
    }

    #[test]
    fn an_answer_that_comes_after_the_permission_was_given_back_is_not_kept() {
        for token in [None, Some("token-from-yesterday")] {
            let w = World::new(User::AllowsLate);
            w.kept.keep(token);
            let app = w.app();
            std::thread::scope(|s| {
                let asked = s.spawn(|| app.ask().unwrap());
                let start = Instant::now();
                while w.seen().offered.is_empty() && start.elapsed() < Duration::from_secs(2) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                app.forget();
                w.kept.keep(None);
                assert!(!asked.join().unwrap());
            });
            assert_eq!(w.seen().questions, 1);
            assert_eq!(w.kept.token(), None);
            assert!(!app.allowed());
        }
    }

    #[test]
    fn a_session_that_ends_half_way_is_not_used_again() {
        let w = World::new(User::Allows);
        let app = w.app();
        assert!(app.ask().unwrap());
        w.seen().ends_after = Some(1);
        assert!(app.paste(PasteChord::CtrlV).is_err());
        assert_eq!(w.seen().keys, CTRL_V[..1], "no key after the end");
        w.seen().keys.clear();
        app.paste(PasteChord::CtrlV).unwrap();
        assert_eq!(w.seen().keys, CTRL_V);
        assert_eq!(w.seen().questions, 1);
    }

    #[test]
    fn a_session_the_user_ended_is_started_again() {
        let w = World::new(User::Allows);
        let app = w.app();
        assert!(app.ask().unwrap());
        w.seen().ends_after = Some(4);
        app.paste(PasteChord::CtrlV).unwrap();
        // The word that it ended takes a moment.
        let start = Instant::now();
        while app.live().is_some() && start.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(5));
        }
        app.paste(PasteChord::CtrlV).unwrap();
        assert_eq!(w.seen().keys.len(), 8);
    }

    #[test]
    fn it_ends_when_idle_but_only_if_it_can_come_back() {
        for keeps in [true, false] {
            let w = World::new(User::Allows);
            w.seen().keeps = keeps;
            let app = Remote { linger: Duration::from_millis(200), ..w.app() };
            assert!(app.ask().unwrap());
            app.paste(PasteChord::CtrlV).unwrap();
            std::thread::sleep(Duration::from_millis(500));
            assert_eq!(app.live().is_none(), keeps);
            assert!(app.allowed());
            app.paste(PasteChord::CtrlV).unwrap();
            let seen = w.seen();
            assert_eq!((seen.questions, seen.keys.len()), (1, 8));
        }
    }

    #[test]
    fn layouts_that_disagree_get_the_letter_and_the_desktop_finds_the_key() {
        let w = World::new(User::Allows);
        let app = w.app_with(|| Ok(Found::Depends));
        assert!(app.ask().unwrap());
        app.paste(PasteChord::CtrlShiftV).unwrap();
        let down: Vec<Press> = w.seen().keys.iter().filter(|k| k.1).map(|k| k.0).collect();
        assert_eq!(down, [Press::Sym(0xffe3), Press::Sym(0xffe1), Press::Sym(0x76)]);
    }

    #[test]
    fn a_desktop_without_the_portal_is_an_error_and_keeps_the_token() {
        let private = Private::start();
        let kept = Arc::new(Kept::default());
        kept.keep(Some("token-1"));
        let app = Remote::new(private.bus.clone(), kept.clone(), Arc::new(|| Ok(Found::Codes(Codes::US))));
        assert!(app.get_ready().is_err());
        assert_eq!(kept.token().as_deref(), Some("token-1"));
    }
}
