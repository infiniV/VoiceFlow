use super::fake::{Fake, Offers, Way};
use super::*;
use std::os::unix::net::UnixListener;
use std::sync::Mutex;
use vf_core::MethodPref;

const V056: Offers = Offers { vicinae: Some(1), xx: None };
const V057: Offers = Offers { vicinae: Some(1), xx: Some(1) };
const XX_ONLY: Offers = Offers { vicinae: None, xx: Some(1) };

const CTRL: u32 = 2;
const SUPER: u32 = 8;
const CTRL_L: u32 = 0xffe3;
const SUPER_L: u32 = 0xffeb;
const F9: u32 = 0xffc6;

const PRESS: HotkeyEvent = HotkeyEvent::Pressed(Action::Hold);
const RELEASE: HotkeyEvent = HotkeyEvent::Released(Action::Hold);

/// Long enough for a busy machine; only a failing test waits this long.
const PATIENCE: Duration = Duration::from_secs(8);

fn hold(chord: &str) -> Hotkeys {
    Hotkeys {
        hold: Some(chord.parse().unwrap()),
        toggle: None,
        fix_last: None,
        paste_last: None,
        language_hold: None,
        method: MethodPref::Auto,
    }
}

type Desk = Arc<Mutex<Option<Fake>>>;

fn desk(offers: Offers, lines: &[Way]) -> Desk {
    Arc::new(Mutex::new(Some(Fake::start(offers, lines))))
}

fn place(desk: &Desk, hyprland: Option<PathBuf>) -> Place {
    let desk = desk.clone();
    let connect = move || -> Result<Connection> {
        let socket = desk.lock().unwrap().as_ref().context("the compositor is away")?.connect();
        Ok(Connection::from_socket(socket)?)
    };
    Place { connect: Box::new(connect), hyprland }
}

struct Run {
    desk: Desk,
    direct: Direct,
    events: mpsc::UnboundedReceiver<HotkeyEvent>,
}

impl Run {
    async fn start(offers: Offers, lines: &[Way], chord: &str) -> Run {
        Run::start_at(offers, lines, chord, None).await
    }

    async fn start_at(offers: Offers, lines: &[Way], chord: &str, hyprland: Option<PathBuf>) -> Run {
        let desk = desk(offers, lines);
        let (tx, events) = mpsc::unbounded_channel();
        let direct = Direct::start(&hold(chord), tx, place(&desk, hyprland)).await.unwrap();
        Run { desk, direct, events }
    }

    fn with<T>(&self, f: impl FnOnce(&Fake) -> T) -> T {
        f(self.desk.lock().unwrap().as_ref().unwrap())
    }

    fn key(&self, sym: u32, mods: u32, down: bool) {
        self.with(|d| d.key(sym, mods, down));
    }

    fn route(&self) -> Option<Route> {
        self.direct.routes().borrow().get(&Action::Hold).copied()
    }

    async fn until(&self, route: Route) {
        let mut routes = self.direct.routes();
        let there = routes.wait_for(|r| r.get(&Action::Hold) == Some(&route));
        tokio::time::timeout(PATIENCE, there).await.unwrap_or_else(|_| panic!("never became {route:?}")).unwrap();
    }

    async fn next(&mut self) -> HotkeyEvent {
        tokio::time::timeout(PATIENCE, self.events.recv()).await.expect("no event").expect("the thread ended")
    }

    /// Nothing more was sent. F9 on another client would not prove it, so this waits a little.
    async fn silent(&mut self) {
        let more = tokio::time::timeout(Duration::from_millis(100), self.events.recv()).await;
        assert!(more.is_err(), "unexpected {more:?}");
    }
}

#[test]
fn a_chord_of_modifiers_has_one_way_per_last_key() {
    let ways = |c: &str| ways(&c.parse().unwrap());
    assert_eq!(ways("Ctrl+Super"), Some(vec![(CTRL_L, SUPER), (SUPER_L, CTRL)]));
    assert_eq!(ways("F9"), Some(vec![(F9, 0)]));
    assert_eq!(ways("Shift+Super+A"), Some(vec![(0x61, 1 | SUPER)]));
    assert_eq!(ways("Fn+V"), None);
}

#[tokio::test]
async fn hyprland_056_reports_ctrl_super_in_every_order() {
    // The order the keys go down in, then the order they come up in.
    let ctrl = (CTRL_L, CTRL);
    let sup = (SUPER_L, SUPER);
    for (first, second) in [(ctrl, sup), (sup, ctrl)] {
        for (up1, up2) in [(first, second), (second, first)] {
            let mut r = Run::start(V056, &[], "Ctrl+Super").await;
            assert_eq!(r.route(), Some(Route::Direct));
            r.key(first.0, 0, true);
            r.key(second.0, first.1, true);
            assert_eq!(r.next().await, PRESS);
            r.key(up1.0, CTRL | SUPER, false);
            r.key(up2.0, up2.1, false);
            assert_eq!(r.next().await, RELEASE);
            r.silent().await;
        }
    }
}

#[tokio::test]
async fn both_protocols_report_a_single_key() {
    for offers in [V056, V057, XX_ONLY] {
        let mut r = Run::start(offers, &[], "F9").await;
        assert_eq!(r.route(), Some(Route::Direct));
        r.key(F9, 0, true);
        assert_eq!(r.next().await, PRESS);
        r.key(F9, 0, false);
        assert_eq!(r.next().await, RELEASE);
    }
}

#[tokio::test]
async fn a_chord_that_057_only_taps_is_never_asked_for() {
    for offers in [V057, XX_ONLY] {
        let r = Run::start(offers, &[], "Ctrl+Super").await;
        assert_eq!(r.route(), Some(Route::NotOffered));
        assert_eq!(r.with(Fake::asked), []);
    }
}

#[tokio::test]
async fn a_newer_version_of_the_protocol_is_spoken_at_the_version_we_know() {
    let mut r = Run::start(Offers { vicinae: Some(2), xx: None }, &[], "Ctrl+Super").await;
    r.key(SUPER_L, CTRL, true);
    assert_eq!(r.next().await, PRESS);
}

#[tokio::test]
async fn without_a_protocol_it_does_not_start() {
    let (tx, _events) = mpsc::unbounded_channel();
    let desk = desk(Offers::default(), &[]);
    let e = Direct::start(&hold("F9"), tx, place(&desk, None)).await.err().unwrap();
    assert!(e.to_string().contains("no hotkey protocol"), "{e:#}");
    *desk.lock().unwrap() = None;
    let (tx, _events) = mpsc::unbounded_channel();
    assert!(Direct::start(&hold("F9"), tx, place(&desk, None)).await.is_err());
}

#[tokio::test]
async fn a_chord_that_is_partly_taken_is_given_back_whole() {
    let mut r = Run::start(V056, &[(SUPER_L, CTRL)], "Ctrl+Super").await;
    assert_eq!(r.route(), Some(Route::Taken));
    r.key(CTRL_L, SUPER, true);
    r.key(CTRL_L, SUPER, false);
    r.silent().await;
    assert_eq!(r.with(Fake::bound), [], "the other half must not stay ours");
}

#[tokio::test]
async fn a_key_the_compositor_never_hands_out_is_not_offered() {
    let r = Run::start(V056, &[], "Insert").await;
    assert_eq!(r.route(), Some(Route::NotOffered));
}

/// Stands in for Hyprland's two sockets.
struct Sockets {
    dir: tempfile::TempDir,
    events: Arc<Mutex<Vec<UnixStream>>>,
    locked: Arc<Mutex<bool>>,
}

impl Sockets {
    fn new() -> Sockets {
        let dir = tempfile::tempdir().unwrap();
        let events: Arc<Mutex<Vec<UnixStream>>> = Arc::default();
        let locked: Arc<Mutex<bool>> = Arc::default();
        let listen = UnixListener::bind(dir.path().join(".socket2.sock")).unwrap();
        let all = events.clone();
        std::thread::spawn(move || {
            for s in listen.incoming() {
                all.lock().unwrap().push(s.unwrap());
            }
        });
        let listen = UnixListener::bind(dir.path().join(".socket.sock")).unwrap();
        let says = locked.clone();
        std::thread::spawn(move || {
            for s in listen.incoming() {
                let mut s = s.unwrap();
                let mut ask = [0u8; 64];
                let n = s.read(&mut ask).unwrap();
                assert_eq!(&ask[..n], b"j/locked");
                let _ = write!(s, "{{\n    \"locked\": {}\n}}\n", says.lock().unwrap());
            }
        });
        Sockets { dir, events, locked }
    }

    async fn reloaded(&self) {
        let waited = tokio::time::timeout(PATIENCE, async {
            while self.events.lock().unwrap().is_empty() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        });
        waited.await.expect("nobody listens for reloads");
        for s in self.events.lock().unwrap().iter_mut() {
            // In two parts, with another event around it.
            let _ = s.write_all(b"activewindow>>a,b\nconfigre");
            let _ = s.write_all(b"loaded>>\n");
        }
    }
}

#[tokio::test]
async fn deleting_the_lines_is_all_it_takes_and_adding_them_gives_the_key_back() {
    let hypr = Sockets::new();
    let taken = [(SUPER_L, CTRL), (CTRL_L, SUPER)];
    let mut r = Run::start_at(V056, &taken, "Ctrl+Super", Some(hypr.dir.path().into())).await;
    assert_eq!(r.route(), Some(Route::Taken));

    r.with(|d| d.lines(&[]));
    hypr.reloaded().await;
    r.until(Route::Direct).await;
    r.key(SUPER_L, CTRL, true);
    assert_eq!(r.next().await, PRESS);

    r.with(|d| d.lines(&taken));
    r.until(Route::Taken).await;
    assert_eq!(r.next().await, RELEASE, "a key that was down can no longer report its end");
    r.key(SUPER_L, CTRL, false);
    r.silent().await;
}

/// The refusal was about the old file, and no other reading of it will come.
#[tokio::test]
async fn a_refusal_from_before_the_file_was_read_again_is_asked_once_more() {
    let hypr = Sockets::new();
    let taken = [(SUPER_L, CTRL), (CTRL_L, SUPER)];
    let r = Run::start_at(V056, &taken, "Ctrl+Super", Some(hypr.dir.path().into())).await;
    // At the start, and again once it follows the readings.
    while r.with(Fake::asked).len() < 4 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    r.with(|d| d.lines_late(&[], Duration::from_millis(300)));
    hypr.reloaded().await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    hypr.reloaded().await;
    r.until(Route::Direct).await;
}

#[tokio::test]
async fn a_key_pressed_while_the_screen_is_locked_is_ignored() {
    let hypr = Sockets::new();
    let mut r = Run::start_at(V056, &[], "F9", Some(hypr.dir.path().into())).await;
    *hypr.locked.lock().unwrap() = true;
    r.key(F9, 0, true);
    r.key(F9, 0, false);
    r.silent().await;
    *hypr.locked.lock().unwrap() = false;
    r.key(F9, 0, true);
    assert_eq!(r.next().await, PRESS);
    *hypr.locked.lock().unwrap() = true;
    r.key(F9, 0, false);
    assert_eq!(r.next().await, RELEASE, "the end of a hold always counts");
}

#[tokio::test]
async fn a_compositor_that_restarts_is_asked_again() {
    let mut r = Run::start(V056, &[], "F9").await;
    r.key(F9, 0, true);
    assert_eq!(r.next().await, PRESS);
    *r.desk.lock().unwrap() = None;
    r.silent().await;
    *r.desk.lock().unwrap() = Some(Fake::start(V056, &[]));
    let back = async {
        while r.with(Fake::bound).is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(PATIENCE, back).await.expect("never asked again");
    r.key(F9, 0, true);
    assert_eq!(r.next().await, PRESS);
}

#[tokio::test]
async fn a_compositor_that_comes_back_without_the_protocol_is_reported() {
    let r = Run::start(V056, &[], "F9").await;
    *r.desk.lock().unwrap() = Some(Fake::start(Offers::default(), &[]));
    r.until(Route::NotOffered).await;
    r.direct.update(&hold("F10")).await.unwrap();
    assert_eq!(r.route(), Some(Route::NotOffered));
}

#[tokio::test]
async fn a_hotkey_taken_away_is_reported_and_ends_the_hold() {
    let mut r = Run::start(XX_ONLY, &[], "F9").await;
    r.key(F9, 0, true);
    assert_eq!(r.next().await, PRESS);
    r.with(Fake::remove);
    assert_eq!(r.next().await, RELEASE);
    r.until(Route::Taken).await;
    assert_eq!(r.with(Fake::asked).len(), 1, "the protocol forbids asking again by itself");
}

#[tokio::test]
async fn a_new_chord_replaces_the_old_one_and_lets_go_of_it() {
    let mut r = Run::start(V056, &[], "Ctrl+Super").await;
    r.key(SUPER_L, CTRL, true);
    assert_eq!(r.next().await, PRESS);
    r.direct.update(&hold("F9")).await.unwrap();
    assert_eq!(r.next().await, RELEASE);
    assert_eq!(r.route(), Some(Route::Direct));
    assert_eq!(r.with(Fake::bound), [(F9, 0)]);
    r.key(F9, 0, true);
    assert_eq!(r.next().await, PRESS);
}

/// The compositor counts the app's own keyboard as one more keyboard. It gives out no Ctrl+Shift, so only a hotkey with a
/// key in it can be made of the paste keys here.
#[tokio::test]
async fn the_apps_own_paste_starts_nothing() {
    const V: u32 = 0x76;
    for offers in [V056, V057, XX_ONLY] {
        let mut run = Run::start(offers, &[], "Ctrl+V").await;
        for (sym, mods, down) in [(CTRL_L, 0, true), (V, CTRL, true), (V, CTRL, false), (CTRL_L, CTRL, false)] {
            run.key(sym, mods, down);
        }
        let events = [run.next().await, run.next().await];
        assert_eq!(events, [PRESS, RELEASE]);
        run.silent().await;
        assert_eq!(crate::hands::echo(&events, "Ctrl+V", vf_core::PasteChord::CtrlV, None), [(2, 0), (2, 2)]);
    }
}
