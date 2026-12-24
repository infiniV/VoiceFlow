mod hands;
mod keys;
mod matcher;
mod physical;
#[cfg(target_os = "linux")]
mod portal;
mod snippet;
mod watchdog;
#[cfg(target_os = "linux")]
mod x11;

use anyhow::{anyhow, bail};
use matcher::Matcher;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use vf_core::{Capabilities, Chord, Compositor, HotkeyMethod, Hotkeys, MethodPref, Result, Session};

pub use hands::Hands;
pub use physical::{KeyState, LOOK_EVERY, UP_FOR};
pub use snippet::{BindTarget, HyprSyntax, compositor_snippet, hyprland_snippet};
pub use watchdog::{STUCK_AFTER, Watchdog};

/// The app id portals key on (CONTRACTS §2).
pub const APP_ID: &str = "io.github.infiniv.VoiceFlow";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    Hold,
    Toggle,
    FixLast,
    PasteLast,
    /// A second hold key that forces `stt.alt_language` for its session.
    LanguageHold,
}

impl Action {
    pub const ALL: [Action; 5] =
        [Action::Hold, Action::Toggle, Action::FixLast, Action::PasteLast, Action::LanguageHold];

    /// Stable shortcut id, used for portal shortcuts and Hyprland `global` binds.
    pub fn id(self) -> &'static str {
        match self {
            Action::Hold => "hold",
            Action::Toggle => "toggle",
            Action::FixLast => "fix-last",
            Action::PasteLast => "paste-last",
            Action::LanguageHold => "hold-language",
        }
    }

    /// True for keys that are held or tapped to talk; their release matters.
    pub fn is_held(self) -> bool {
        matches!(self, Action::Hold | Action::LanguageHold)
    }

    pub fn from_id(id: &str) -> Option<Action> {
        Action::ALL.into_iter().find(|a| a.id() == id)
    }
}

/// What a backend reports, as it reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyEvent {
    Pressed(Action),
    Released(Action),
}

/// What the app acts on: a [`HotkeyEvent`] stream cleaned by the [`Watchdog`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEdge {
    Down(Action),
    /// `held` is how long the key was really down, even when the release is reported late.
    Up {
        action: Action,
        held: Duration,
    },
}

pub(crate) fn bindings_of(b: &Hotkeys) -> impl Iterator<Item = (Action, &Chord)> {
    [
        (Action::Hold, &b.hold),
        (Action::Toggle, &b.toggle),
        (Action::FixLast, &b.fix_last),
        (Action::PasteLast, &b.paste_last),
        (Action::LanguageHold, &b.language_hold),
    ]
    .into_iter()
    .filter_map(|(a, c)| c.as_ref().map(|c| (a, c)))
}

struct Raw {
    matcher: Arc<Mutex<Matcher>>,
    events: mpsc::UnboundedSender<HotkeyEvent>,
    stop: Arc<AtomicBool>,
    #[cfg(target_os = "linux")]
    x11_waker: Option<x11::Waker>,
}

impl Drop for Raw {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        #[cfg(target_os = "linux")]
        if let Some(w) = &self.x11_waker {
            w.wake();
        }
    }
}

enum Control {
    CompositorBind,
    Raw(Raw),
    #[cfg(target_os = "linux")]
    Portal(portal::Portal),
}

/// Keeps the backend alive; dropping it unregisters every binding.
pub struct HotkeyHandle {
    method: HotkeyMethod,
    control: Control,
}

impl HotkeyHandle {
    pub fn method(&self) -> HotkeyMethod {
        self.method
    }

    /// Re-registers with new bindings on the same backend.
    pub async fn update(&self, bindings: &Hotkeys) -> Result<()> {
        match &self.control {
            Control::CompositorBind => Ok(()),
            Control::Raw(raw) => {
                let released = raw.matcher.lock().map_err(|_| anyhow!("matcher poisoned"))?.rebind(bindings);
                for ev in released {
                    let _ = raw.events.send(ev);
                }
                Ok(())
            }
            #[cfg(target_os = "linux")]
            Control::Portal(p) => p.update(bindings).await,
        }
    }

    /// What each action is bound to right now. For the portal this is the trigger the desktop
    /// reports, which can be empty on Hyprland until the user adds a `global` bind.
    pub fn triggers(&self) -> Vec<(Action, String)> {
        match &self.control {
            Control::CompositorBind => vec![],
            Control::Raw(raw) => raw.matcher.lock().map(|m| m.triggers()).unwrap_or_default(),
            #[cfg(target_os = "linux")]
            Control::Portal(p) => p.triggers(),
        }
    }
}

/// Picks the first usable backend from `caps.hotkey` (or the forced one) and registers `bindings`.
pub async fn start(
    caps: &Capabilities,
    pref: &MethodPref<HotkeyMethod>,
    bindings: &Hotkeys,
    tx: mpsc::Sender<KeyEdge>,
) -> Result<HotkeyHandle> {
    let order = match pref {
        MethodPref::Force(m) => vec![*m],
        MethodPref::Auto => caps.hotkey.clone(),
    };
    let gnome = matches!(caps.session, Session::Wayland { compositor: Compositor::Gnome });
    let repeat_gap = gnome.then_some(GNOME_REPEAT_GAP);
    let mut errors = Vec::new();
    for method in order {
        let (events_tx, events_rx) = mpsc::unbounded_channel();
        match start_method(method, bindings, events_tx).await {
            Ok(control) => {
                let watchdog = Watchdog::new(if method == HotkeyMethod::Portal { repeat_gap } else { None });
                tokio::spawn(pump(events_rx, tx, watchdog));
                log::info!("hotkeys: using {method:?}");
                return Ok(HotkeyHandle { method, control });
            }
            Err(e) => {
                log::warn!("hotkeys: {method:?} unavailable: {e:#}");
                errors.push(format!("{method:?}: {e:#}"));
            }
        }
    }
    if errors.is_empty() {
        bail!("no hotkey method is usable in this session");
    }
    bail!("no hotkey method started ({})", errors.join("; "))
}

/// GNOME's portal repeats `Activated` every 30 ms after a 500 ms delay and may never send
/// `Deactivated` for chords (research 04 §1.1).
const GNOME_REPEAT_GAP: Duration = Duration::from_millis(550);

async fn start_method(
    method: HotkeyMethod,
    bindings: &Hotkeys,
    events: mpsc::UnboundedSender<HotkeyEvent>,
) -> Result<Control> {
    match method {
        HotkeyMethod::CompositorBind => Ok(Control::CompositorBind),
        HotkeyMethod::Evdev if cfg!(target_os = "linux") => start_handy(bindings, events),
        HotkeyMethod::MacEventTap if cfg!(target_os = "macos") => start_handy(bindings, events),
        HotkeyMethod::WinHook if cfg!(target_os = "windows") => start_handy(bindings, events),
        #[cfg(target_os = "linux")]
        HotkeyMethod::Portal => Ok(Control::Portal(portal::Portal::start(bindings, events).await?)),
        #[cfg(target_os = "linux")]
        HotkeyMethod::X11 => {
            let matcher = Arc::new(Mutex::new(Matcher::new(bindings)));
            let stop = Arc::new(AtomicBool::new(false));
            let waker = x11::spawn(matcher.clone(), events.clone(), stop.clone())?;
            let raw = Raw { matcher, events, stop, x11_waker: Some(waker) };
            Ok(Control::Raw(raw))
        }
        other => bail!("{other:?} does not exist on this OS"),
    }
}

fn start_handy(bindings: &Hotkeys, events: mpsc::UnboundedSender<HotkeyEvent>) -> Result<Control> {
    let listener = handy_keys::KeyboardListener::new()?;
    let matcher = Arc::new(Mutex::new(Matcher::new(bindings)));
    let stop = Arc::new(AtomicBool::new(false));
    let (m, tx, s) = (matcher.clone(), events.clone(), stop.clone());
    std::thread::Builder::new().name("vf-input-handy".into()).spawn(move || {
        while !s.load(Ordering::SeqCst) {
            match listener.recv_timeout(Duration::from_millis(100)) {
                Ok(ev) => {
                    let out = match m.lock() {
                        Ok(mut m) => m.feed(ev.modifiers, ev.key, ev.is_key_down),
                        Err(_) => return,
                    };
                    for e in out {
                        if tx.send(e).is_err() {
                            return;
                        }
                    }
                }
                Err(handy_keys::Error::Timeout) => {}
                Err(e) => {
                    log::error!("hotkeys: handy-keys listener stopped: {e}");
                    return;
                }
            }
        }
    })?;
    #[cfg(target_os = "linux")]
    let raw = Raw { matcher, events, stop, x11_waker: None };
    #[cfg(not(target_os = "linux"))]
    let raw = Raw { matcher, events, stop };
    Ok(Control::Raw(raw))
}

/// Feeds a backend's events through the watchdog until either side closes.
pub async fn pump(rx: mpsc::UnboundedReceiver<HotkeyEvent>, tx: mpsc::Sender<KeyEdge>, wd: Watchdog) {
    pump_checked(rx, tx, wd, None).await
}

/// `pump` that also looks at the keys themselves while one is held, so a release that got lost still ends the hold.
pub async fn pump_checked(
    mut rx: mpsc::UnboundedReceiver<HotkeyEvent>,
    tx: mpsc::Sender<KeyEdge>,
    mut wd: Watchdog,
    mut keys: Option<Box<dyn KeyState>>,
) {
    let origin = Instant::now();
    loop {
        let look = keys.is_some() && !wd.held().is_empty();
        let mut out = tokio::select! {
            ev = rx.recv() => match ev {
                Some(ev) => wd.event(ev, origin.elapsed()),
                None => return,
            },
            _ = tokio::time::sleep(Duration::from_millis(100)), if wd.needs_tick() => wd.tick(origin.elapsed()),
            _ = tokio::time::sleep(LOOK_EVERY), if look => vec![],
            _ = tx.closed() => return,
        };
        if let Some(keys) = &mut keys {
            for action in wd.held() {
                // The clock first: a key seen down was down at least until then.
                let now = origin.elapsed();
                if let Some(up) = wd.look(action, keys.down(action), now) {
                    log::warn!("hotkeys: the release of {} was lost; the keys are up", action.id());
                    keys.release_was_lost(action);
                    out.push(up);
                }
            }
        }
        for ev in out {
            if tx.send(ev).await.is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A backend this OS does not have.
    const FOREIGN: HotkeyMethod =
        if cfg!(target_os = "macos") { HotkeyMethod::WinHook } else { HotkeyMethod::MacEventTap };
    use vf_core::{Os, OverlayMethod};

    fn caps(hotkey: Vec<HotkeyMethod>) -> Capabilities {
        Capabilities {
            os: Os::Linux,
            session: Session::Wayland { compositor: Compositor::Hyprland },
            flatpak: false,
            hotkey,
            inject: vec![],
            clipboard: vec![],
            overlay: OverlayMethod::None,
            tray: false,
            loopback: false,
        }
    }

    fn bindings() -> Hotkeys {
        Hotkeys {
            hold: Some("Ctrl+Super".parse().unwrap()),
            toggle: None,
            fix_last: None,
            paste_last: None,
            language_hold: None,
            method: MethodPref::Auto,
        }
    }

    #[tokio::test]
    async fn falls_through_to_the_first_method_that_starts() {
        let (tx, _rx) = mpsc::channel(8);
        let caps = caps(vec![FOREIGN, HotkeyMethod::CompositorBind]);
        let h = start(&caps, &MethodPref::Auto, &bindings(), tx).await.unwrap();
        assert_eq!(h.method(), HotkeyMethod::CompositorBind);
        h.update(&bindings()).await.unwrap();
    }

    #[tokio::test]
    async fn forced_method_is_the_only_one_tried() {
        let (tx, _rx) = mpsc::channel(8);
        let caps = caps(vec![HotkeyMethod::CompositorBind]);
        let err = start(&caps, &MethodPref::Force(FOREIGN), &bindings(), tx).await.err().unwrap();
        assert!(err.to_string().contains(&format!("{FOREIGN:?}")), "{err}");
    }

    #[tokio::test]
    async fn no_methods_is_an_error() {
        let (tx, _rx) = mpsc::channel(8);
        assert!(start(&caps(vec![]), &MethodPref::Auto, &bindings(), tx).await.is_err());
    }

    #[test]
    fn action_ids_round_trip() {
        for a in Action::ALL {
            assert_eq!(Action::from_id(a.id()), Some(a));
        }
    }
}
