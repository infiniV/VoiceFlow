//! Pause media while dictating (F6): MPRIS players that were playing pause when a dictation
//! begins and resume when it ends (pasted, cancelled or failed). Players that were already
//! paused are left alone. Linux only; macOS and Windows compile `on_begin`/`on_end` to no-ops.
#![cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "media pause is implemented on Linux only"))]

use crate::core::Core;
use std::sync::Mutex;

pub const MPRIS_PREFIX: &str = "org.mpris.MediaPlayer2.";

/// The media players on the bus, behind a trait so the pause/resume rules test without D-Bus.
pub trait Players {
    /// Bus names of the MPRIS players present now.
    fn list(&self) -> Vec<String>;
    /// `PlaybackStatus` ("Playing", "Paused", "Stopped"), or `None` when the player is gone.
    fn status(&self, bus: &str) -> Option<String>;
    fn pause(&self, bus: &str);
    fn play(&self, bus: &str);
}

/// Remembers which players this app paused, so only those are resumed.
#[derive(Default)]
pub struct Pauser {
    paused: Mutex<Vec<String>>,
}

impl Pauser {
    /// Pause every player reporting "Playing" and remember it.
    pub fn begin(&self, players: &dyn Players) {
        let mut paused = self.paused.lock().unwrap_or_else(|e| e.into_inner());
        for bus in players.list() {
            if paused.contains(&bus) || players.status(&bus).as_deref() != Some("Playing") {
                continue;
            }
            players.pause(&bus);
            log::info!("media: paused {bus}");
            paused.push(bus);
        }
    }

    /// Resume the players `begin` paused, then forget them. A player that vanished, or that the
    /// user stopped or resumed meanwhile, is skipped. Calling it again does nothing.
    pub fn end(&self, players: &dyn Players) {
        let taken = std::mem::take(&mut *self.paused.lock().unwrap_or_else(|e| e.into_inner()));
        for bus in taken {
            if players.status(&bus).as_deref() == Some("Paused") {
                players.play(&bus);
                log::info!("media: resumed {bus}");
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.paused.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
    }
}

/// `begin` gated on the setting; with it off the bus is never touched.
pub fn begin_if(enabled: bool, pauser: &Pauser, players: &dyn Players) {
    if enabled {
        pauser.begin(players);
    }
}

/// Called when a dictation session starts capturing. Never blocks the caller.
pub fn on_begin(core: &Core) {
    let enabled = core.settings().audio.pause_media && !crate::core::headless();
    if enabled {
        imp::send(imp::Cmd::Begin { enabled });
    }
}

/// Called when a dictation is pasted, cancelled or fails. Resumes only what `on_begin` paused,
/// so it also runs when the setting was switched off mid-dictation; with nothing paused it does
/// no bus calls.
pub fn on_end(_core: &Core) {
    imp::send(imp::Cmd::End);
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{MPRIS_PREFIX, Pauser, Players, begin_if};
    use std::future::Future;
    use std::sync::OnceLock;
    use std::sync::mpsc::{Sender, channel};
    use std::time::{Duration, Instant};
    use zbus::{Connection, OwnedVariant};

    /// Total time one begin or end may spend on D-Bus, so a hung player never holds anything up.
    const BUDGET: Duration = Duration::from_millis(300);

    pub enum Cmd {
        Begin { enabled: bool },
        End,
    }

    static WORKER: OnceLock<Option<Sender<Cmd>>> = OnceLock::new();

    /// Commands run in order on one worker thread, so an `End` can never overtake the `Begin`
    /// before it. `End` before any `Begin` does not start the worker.
    pub fn send(cmd: Cmd) {
        if matches!(cmd, Cmd::End) && WORKER.get().is_none() {
            return;
        }
        if let Some(tx) = WORKER.get_or_init(start) {
            tx.send(cmd).ok();
        }
    }

    fn start() -> Option<Sender<Cmd>> {
        let (tx, rx) = channel::<Cmd>();
        let spawned = std::thread::Builder::new().name("vf-media".into()).spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(e) => return log::warn!("media: no runtime: {e}"),
            };
            let pauser = Pauser::default();
            let mut conn: Option<Connection> = None;
            for cmd in rx {
                if matches!(cmd, Cmd::End) && pauser.is_empty() {
                    continue;
                }
                let deadline = Instant::now() + BUDGET;
                if conn.is_none() {
                    conn = match rt.block_on(async { tokio::time::timeout(BUDGET, Connection::session()).await }) {
                        Ok(Ok(c)) => Some(c),
                        Ok(Err(e)) => {
                            log::warn!("media: session bus: {e}");
                            None
                        }
                        Err(_) => {
                            log::warn!("media: session bus timed out");
                            None
                        }
                    };
                }
                let Some(c) = conn.as_ref() else { continue };
                let players = DbusPlayers { conn: c, rt: &rt, deadline };
                match cmd {
                    Cmd::Begin { enabled } => begin_if(enabled, &pauser, &players),
                    Cmd::End => pauser.end(&players),
                }
            }
        });
        match spawned {
            Ok(_) => Some(tx),
            Err(e) => {
                log::warn!("media: worker thread: {e}");
                None
            }
        }
    }

    /// MPRIS over the session bus. Every call shares one deadline; past it calls fail fast.
    pub struct DbusPlayers<'a> {
        pub conn: &'a Connection,
        pub rt: &'a tokio::runtime::Runtime,
        pub deadline: Instant,
    }

    impl DbusPlayers<'_> {
        fn run<T>(&self, what: &str, fut: impl Future<Output = zbus::Result<T>>) -> Option<T> {
            let left = self.deadline.saturating_duration_since(Instant::now());
            match self.rt.block_on(async { tokio::time::timeout(left, fut).await }) {
                Ok(Ok(v)) => Some(v),
                Ok(Err(e)) => {
                    log::debug!("media: {what}: {e}");
                    None
                }
                Err(_) => {
                    log::warn!("media: {what} timed out");
                    None
                }
            }
        }

        fn call(&self, bus: &str, method: &str) {
            self.run(method, async {
                self.conn
                    .call_method(
                        Some(bus),
                        "/org/mpris/MediaPlayer2",
                        Some("org.mpris.MediaPlayer2.Player"),
                        method,
                        &(),
                    )
                    .await
                    .map(|_| ())
            });
        }
    }

    impl Players for DbusPlayers<'_> {
        fn list(&self) -> Vec<String> {
            self.run("ListNames", async {
                let msg = self
                    .conn
                    .call_method(
                        Some("org.freedesktop.DBus"),
                        "/org/freedesktop/DBus",
                        Some("org.freedesktop.DBus"),
                        "ListNames",
                        &(),
                    )
                    .await?;
                msg.body().deserialize::<Vec<String>>()
            })
            .unwrap_or_default()
            .into_iter()
            .filter(|n| n.starts_with(MPRIS_PREFIX))
            .collect()
        }

        fn status(&self, bus: &str) -> Option<String> {
            self.run("PlaybackStatus", async {
                let msg = self
                    .conn
                    .call_method(
                        Some(bus),
                        "/org/mpris/MediaPlayer2",
                        Some("org.freedesktop.DBus.Properties"),
                        "Get",
                        &("org.mpris.MediaPlayer2.Player", "PlaybackStatus"),
                    )
                    .await?;
                let v: OwnedVariant = msg.body().deserialize()?;
                Ok(String::try_from(&*v).ok())
            })
            .flatten()
        }

        fn pause(&self, bus: &str) {
            self.call(bus, "Pause");
        }

        fn play(&self, bus: &str) {
            self.call(bus, "Play");
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    pub enum Cmd {
        Begin { enabled: bool },
        End,
    }

    pub fn send(_cmd: Cmd) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// In-memory players: bus name -> status. Records every Pause/Play call.
    #[derive(Default)]
    struct FakePlayers {
        status: Mutex<BTreeMap<String, String>>,
        calls: Mutex<Vec<String>>,
    }

    impl FakePlayers {
        fn with(players: &[(&str, &str)]) -> Self {
            let f = FakePlayers::default();
            for (bus, st) in players {
                f.status.lock().unwrap().insert(format!("{MPRIS_PREFIX}{bus}"), st.to_string());
            }
            f
        }
        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
        fn set(&self, bus: &str, st: &str) {
            self.status.lock().unwrap().insert(format!("{MPRIS_PREFIX}{bus}"), st.to_string());
        }
        fn remove(&self, bus: &str) {
            self.status.lock().unwrap().remove(&format!("{MPRIS_PREFIX}{bus}"));
        }
    }

    impl Players for FakePlayers {
        fn list(&self) -> Vec<String> {
            self.status.lock().unwrap().keys().cloned().collect()
        }
        fn status(&self, bus: &str) -> Option<String> {
            self.status.lock().unwrap().get(bus).cloned()
        }
        fn pause(&self, bus: &str) {
            self.calls.lock().unwrap().push(format!("pause {}", &bus[MPRIS_PREFIX.len()..]));
            if let Some(s) = self.status.lock().unwrap().get_mut(bus) {
                *s = "Paused".into();
            }
        }
        fn play(&self, bus: &str) {
            self.calls.lock().unwrap().push(format!("play {}", &bus[MPRIS_PREFIX.len()..]));
            if let Some(s) = self.status.lock().unwrap().get_mut(bus) {
                *s = "Playing".into();
            }
        }
    }

    #[test]
    fn pauses_only_playing() {
        let f = FakePlayers::with(&[("spotify", "Playing"), ("mpv", "Paused"), ("vlc", "Stopped")]);
        let p = Pauser::default();
        p.begin(&f);
        assert_eq!(f.calls(), ["pause spotify"]);
    }

    #[test]
    fn resumes_only_what_it_paused() {
        let f = FakePlayers::with(&[("spotify", "Playing"), ("firefox.instance_1_2", "Playing"), ("mpv", "Paused")]);
        let p = Pauser::default();
        p.begin(&f);
        p.end(&f);
        assert_eq!(
            f.calls(),
            ["pause firefox.instance_1_2", "pause spotify", "play firefox.instance_1_2", "play spotify"]
        );
        assert_eq!(f.status(&format!("{MPRIS_PREFIX}mpv")).as_deref(), Some("Paused"));
    }

    #[test]
    fn end_is_idempotent() {
        let f = FakePlayers::with(&[("spotify", "Playing")]);
        let p = Pauser::default();
        p.end(&f);
        p.begin(&f);
        p.end(&f);
        p.end(&f);
        assert_eq!(f.calls(), ["pause spotify", "play spotify"]);
        assert!(p.is_empty());
    }

    #[test]
    fn player_that_vanished_is_skipped() {
        let f = FakePlayers::with(&[("spotify", "Playing"), ("mpv", "Playing")]);
        let p = Pauser::default();
        p.begin(&f);
        f.remove("mpv");
        p.end(&f);
        assert_eq!(f.calls(), ["pause mpv", "pause spotify", "play spotify"]);
        assert!(p.is_empty());
    }

    #[test]
    fn user_stopped_player_is_not_restarted() {
        let f = FakePlayers::with(&[("spotify", "Playing")]);
        let p = Pauser::default();
        p.begin(&f);
        f.set("spotify", "Stopped");
        p.end(&f);
        assert_eq!(f.calls(), ["pause spotify"]);
    }

    #[test]
    fn setting_off_does_nothing() {
        let f = FakePlayers::with(&[("spotify", "Playing")]);
        let p = Pauser::default();
        begin_if(false, &p, &f);
        p.end(&f);
        assert!(f.calls().is_empty());
        begin_if(true, &p, &f);
        assert_eq!(f.calls(), ["pause spotify"]);
    }

    /// Reads the real session bus and prints MPRIS names. Never calls Pause or Play.
    /// Run: `cargo test -p voiceflow media::tests::list_real_players -- --ignored --nocapture`
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn list_real_players() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let conn = rt.block_on(zbus::Connection::session()).unwrap();
        let players = imp::DbusPlayers {
            conn: &conn,
            rt: &rt,
            deadline: std::time::Instant::now() + std::time::Duration::from_secs(2),
        };
        let names = players.list();
        println!("{} MPRIS player(s)", names.len());
        for bus in names {
            println!("{bus}");
        }
        assert_eq!(players.status("org.mpris.MediaPlayer2.vf-test-absent"), None);
    }
}
