//! The compositor's own hotkeys, and beside them on Hyprland the portal, which carries the lines a user may have in
//! their settings file. Both run at once, so deleting those lines is all it takes to switch.

use crate::portal::Portal;
use crate::reach::{Reach, Route};
use crate::wl_hotkey::{Direct, Place, Routes};
use crate::{Action, HotkeyEvent, bindings_of};
use anyhow::bail;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};
use vf_core::{HotkeyMethod, Hotkeys, Result};

/// A press that both sources report arrives from the second one within this time.
const SAME_PRESS: Duration = Duration::from_millis(300);
/// How long to wait before asking an absent portal again: twice as long each time, up to this.
const PORTAL_RETRY: Duration = Duration::from_secs(60);

pub(crate) struct Desktop {
    direct: Direct,
    bindings: watch::Sender<Hotkeys>,
    reach: Arc<watch::Sender<Reach>>,
}

impl Desktop {
    /// `lines` when the user's settings file can send keys through the portal.
    pub async fn start(b: &Hotkeys, events: mpsc::UnboundedSender<HotkeyEvent>, lines: bool) -> Result<Desktop> {
        let (direct_tx, direct_rx) = mpsc::unbounded_channel();
        let (line_tx, line_rx) = mpsc::unbounded_channel();
        let direct = Direct::start(b, direct_tx, Place::here()).await?;
        let routes = direct.routes();
        let route = routes.borrow().get(&Action::Hold).copied();
        if b.hold.is_some() && route != Some(Route::Direct) && !lines {
            bail!("the compositor does not give out this key ({route:?})");
        }
        let (bindings, asked) = watch::channel(b.clone());
        if lines {
            tokio::spawn(keep_portal(asked, line_tx));
        }
        let reach = Reach { method: Some(HotkeyMethod::WaylandHotkey), route, ..Reach::default() };
        let reach = Arc::new(watch::Sender::new(reach));
        tokio::spawn(merge(direct_rx, line_rx, routes, reach.clone(), events));
        Ok(Desktop { direct, bindings, reach })
    }

    pub async fn update(&self, b: &Hotkeys) -> Result<()> {
        self.reach.send_if_modified(|r| std::mem::take(&mut r.line_heard));
        self.bindings.send_replace(b.clone());
        self.direct.update(b).await
    }

    pub fn reach(&self) -> watch::Receiver<Reach> {
        self.reach.subscribe()
    }

    pub fn triggers(&self) -> Vec<(Action, String)> {
        let routes = self.direct.routes();
        let routes = routes.borrow();
        bindings_of(&self.bindings.borrow())
            .filter(|(a, _)| routes.get(a) == Some(&Route::Direct))
            .map(|(a, c)| (a, c.to_string()))
            .collect()
    }
}

/// Holds a portal session for as long as the app wants hotkeys. A portal that is missing or restarts is asked again.
async fn keep_portal(mut bindings: watch::Receiver<Hotkeys>, events: mpsc::UnboundedSender<HotkeyEvent>) {
    let mut wait = Duration::from_secs(1);
    loop {
        let b = bindings.borrow_and_update().clone();
        match Portal::start(&b, events.clone()).await {
            Ok(portal) => {
                wait = Duration::from_secs(1);
                loop {
                    if bindings.changed().await.is_err() {
                        return;
                    }
                    let b = bindings.borrow_and_update().clone();
                    if let Err(e) = portal.update(&b).await {
                        log::warn!("portal: could not register the new keys, starting over: {e:#}");
                        break;
                    }
                }
            }
            Err(e) => log::info!("portal: no hotkeys from the settings file yet: {e:#}"),
        }
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            c = bindings.changed() => if c.is_err() { return },
        }
        wait = (wait * 2).min(PORTAL_RETRY);
    }
}

/// Drops the second report of one press.
#[derive(Default)]
struct Echo(HashMap<Action, (bool, Instant)>);

impl Echo {
    /// Whether `ev` is news. Releases always pass: the watchdog drops the one that has no press.
    fn passes(&mut self, from_line: bool, ev: HotkeyEvent, now: Instant) -> bool {
        let HotkeyEvent::Pressed(a) = ev else { return true };
        if let Some((line, at)) = self.0.get(&a)
            && *line != from_line
            && now.saturating_duration_since(*at) < SAME_PRESS
        {
            return false;
        }
        self.0.insert(a, (from_line, now));
        true
    }
}

async fn merge(
    mut direct: mpsc::UnboundedReceiver<HotkeyEvent>,
    mut line: mpsc::UnboundedReceiver<HotkeyEvent>,
    mut routes: watch::Receiver<Routes>,
    reach: Arc<watch::Sender<Reach>>,
    events: mpsc::UnboundedSender<HotkeyEvent>,
) {
    let mut echo = Echo::default();
    loop {
        let (from_line, ev) = tokio::select! {
            Some(ev) = direct.recv() => (false, ev),
            Some(ev) = line.recv() => (true, ev),
            Ok(()) = routes.changed() => {
                let route = routes.borrow_and_update().get(&Action::Hold).copied();
                reach.send_if_modified(|r| std::mem::replace(&mut r.route, route) != route);
                continue;
            }
            else => return,
        };
        if from_line && ev == HotkeyEvent::Pressed(Action::Hold) {
            reach.send_if_modified(|r| !std::mem::replace(&mut r.line_heard, true));
        }
        if echo.passes(from_line, ev, Instant::now()) && events.send(ev).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{KeyEdge, Watchdog, pump};
    use HotkeyEvent::{Pressed, Released};

    const PRESS: HotkeyEvent = Pressed(Action::Hold);
    const RELEASE: HotkeyEvent = Released(Action::Hold);

    /// Plays reports (time, from a line, event) through the merge and the watchdog. Returns the edges the app sees.
    async fn play(reports: &[(u64, bool, HotkeyEvent)]) -> (Vec<KeyEdge>, Reach) {
        let (direct_tx, direct_rx) = mpsc::unbounded_channel();
        let (line_tx, line_rx) = mpsc::unbounded_channel();
        let (routes_tx, routes) = watch::channel(Routes::from([(Action::Hold, Route::Direct)]));
        let (raw_tx, raw_rx) = mpsc::unbounded_channel();
        let (tx, mut edges) = mpsc::channel(32);
        let reach = Arc::new(watch::Sender::new(Reach::default()));
        let merging = tokio::spawn(merge(direct_rx, line_rx, routes, reach.clone(), raw_tx));
        tokio::spawn(pump(raw_rx, tx, Watchdog::new(None)));
        let t0 = Instant::now();
        for (at, from_line, ev) in reports {
            tokio::time::sleep_until((t0 + Duration::from_millis(*at)).into()).await;
            if *from_line { &line_tx } else { &direct_tx }.send(*ev).unwrap();
        }
        drop((direct_tx, line_tx, routes_tx));
        merging.await.unwrap();
        let mut out = vec![];
        while let Some(e) = edges.recv().await {
            out.push(e);
        }
        (out, reach.borrow().clone())
    }

    fn downs(edges: &[KeyEdge]) -> usize {
        edges.iter().filter(|e| matches!(e, KeyEdge::Down(_))).count()
    }

    #[tokio::test]
    async fn one_press_from_a_line_and_the_protocol_is_one_take() {
        for line_first in [true, false] {
            let hold = [
                (0, line_first, PRESS),
                (120, !line_first, PRESS),
                (600, line_first, RELEASE),
                (610, !line_first, RELEASE),
            ];
            let (edges, reach) = play(&hold).await;
            assert_eq!((downs(&edges), edges.len()), (1, 2), "{edges:?}");
            assert!(reach.line_heard);
            // The slower source reports the whole tap after the faster one has ended it.
            let tap = [
                (0, line_first, PRESS),
                (60, line_first, RELEASE),
                (150, !line_first, PRESS),
                (210, !line_first, RELEASE),
            ];
            let (edges, _) = play(&tap).await;
            assert_eq!((downs(&edges), edges.len()), (1, 2), "{edges:?}");
        }
    }

    #[tokio::test]
    async fn two_quick_presses_from_one_source_stay_two() {
        let (edges, reach) =
            play(&[(0, false, PRESS), (60, false, RELEASE), (200, false, PRESS), (260, false, RELEASE)]).await;
        assert_eq!(downs(&edges), 2, "{edges:?}");
        assert!(!reach.line_heard);
    }

    #[tokio::test]
    async fn a_new_route_is_told_on() {
        let (direct_tx, direct_rx) = mpsc::unbounded_channel();
        let (_line_tx, line_rx) = mpsc::unbounded_channel();
        let (routes_tx, routes) = watch::channel(Routes::from([(Action::Hold, Route::Taken)]));
        let (raw_tx, _raw_rx) = mpsc::unbounded_channel();
        let reach = Arc::new(watch::Sender::new(Reach { route: Some(Route::Taken), ..Reach::default() }));
        let mut seen = reach.subscribe();
        tokio::spawn(merge(direct_rx, line_rx, routes, reach, raw_tx));
        routes_tx.send_replace(Routes::from([(Action::Hold, Route::Direct)]));
        let told = seen.wait_for(|r| r.route == Some(Route::Direct));
        tokio::time::timeout(Duration::from_secs(5), told).await.expect("never told").unwrap();
        drop(direct_tx);
    }
}
