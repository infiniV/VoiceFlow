use crate::{APP_ID, Action, HotkeyEvent, bindings_of};
use anyhow::{Context, anyhow};
use ashpd::AppID;
use ashpd::desktop::Session;
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use futures_util::StreamExt;
use std::sync::{Arc, Mutex};
use tokio::sync::{mpsc, oneshot};
use vf_core::{Chord, Hotkeys, Key, Result};

type Triggers = Arc<Mutex<Vec<(Action, String)>>>;

enum Cmd {
    Update(Hotkeys, oneshot::Sender<Result<()>>),
}

/// The one GlobalShortcuts session this process holds, owned by a task. Activated maps to Pressed, Deactivated to Released.
/// Dropping the handle closes the session.
pub struct Portal {
    cmd: mpsc::Sender<Cmd>,
    triggers: Triggers,
}

/// XDG shortcut trigger (`CTRL+LOGO+F9`). Modifier-only chords have no trigger form.
fn preferred_trigger(chord: &Chord) -> Option<String> {
    let key = crate::keys::keysym_name(chord.key()?)?;
    let mut parts: Vec<String> = chord
        .modifiers()
        .map(|m| match m {
            Key::Ctrl => Some("CTRL"),
            Key::Shift => Some("SHIFT"),
            Key::Alt => Some("ALT"),
            Key::Super => Some("LOGO"),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .map(str::to_string)
        .collect();
    parts.push(key);
    Some(parts.join("+"))
}

fn description(a: Action) -> &'static str {
    match a {
        Action::Hold => "VoiceFlow: tap or hold to dictate",
        Action::Toggle => "VoiceFlow: start or stop dictation",
        Action::FixLast => "VoiceFlow: fix the last dictation",
        Action::PasteLast => "VoiceFlow: paste the last dictation",
        Action::LanguageHold => "VoiceFlow: tap or hold to dictate in your second language",
        Action::Command => "VoiceFlow: hold to give a command for the selected text",
    }
}

async fn bind(gs: &GlobalShortcuts, bindings: &Hotkeys, triggers: &Triggers) -> Result<Session<GlobalShortcuts>> {
    let session = gs.create_session(Default::default()).await.context("GlobalShortcuts CreateSession")?;
    let shortcuts: Vec<NewShortcut> = bindings_of(bindings)
        .map(|(a, c)| NewShortcut::new(a.id(), description(a)).preferred_trigger(preferred_trigger(c).as_deref()))
        .collect();
    let response = gs
        .bind_shortcuts(&session, &shortcuts, None, Default::default())
        .await
        .context("GlobalShortcuts BindShortcuts")?
        .response()
        .context("GlobalShortcuts BindShortcuts response")?;
    let bound: Vec<(Action, String)> = response
        .shortcuts()
        .iter()
        .filter_map(|s| Some((Action::from_id(s.id())?, s.trigger_description().to_string())))
        .collect();
    log::info!("portal bound {bound:?}");
    *triggers.lock().map_err(|_| anyhow!("triggers poisoned"))? = bound;
    Ok(session)
}

impl Portal {
    pub async fn start(bindings: &Hotkeys, events: mpsc::UnboundedSender<HotkeyEvent>) -> Result<Portal> {
        // xdg-desktop-portal >= 1.19 registers a host app only if `<APP_ID>.desktop` is installed.
        // Older portals accept an unregistered app, so a failure here is not fatal by itself.
        let registered = ashpd::register_host_app(APP_ID.parse::<AppID>()?).await;
        if let Err(e) = &registered {
            log::warn!("portal: host app registration failed: {e}");
        }
        let gs = GlobalShortcuts::new().await.context("GlobalShortcuts portal")?;
        let mut activated = gs.receive_activated().await?;
        let mut deactivated = gs.receive_deactivated().await?;
        let triggers = Triggers::default();
        let mut session = bind(&gs, bindings, &triggers).await.with_context(|| match &registered {
            Ok(()) => String::new(),
            Err(e) => format!("host app registration as {APP_ID} failed ({e}); is {APP_ID}.desktop installed?"),
        })?;
        let (cmd, mut cmd_rx) = mpsc::channel::<Cmd>(4);
        let task_triggers = triggers.clone();
        tokio::spawn(async move {
            loop {
                let ev = tokio::select! {
                    Some(a) = activated.next() => Action::from_id(a.shortcut_id()).map(HotkeyEvent::Pressed),
                    Some(d) = deactivated.next() => Action::from_id(d.shortcut_id()).map(HotkeyEvent::Released),
                    c = cmd_rx.recv() => match c {
                        Some(Cmd::Update(b, reply)) => {
                            let _ = session.close().await;
                            let r = bind(&gs, &b, &task_triggers).await.map(|s| session = s);
                            let _ = reply.send(r);
                            None
                        }
                        None => break,
                    },
                };
                if let Some(ev) = ev
                    && events.send(ev).is_err()
                {
                    break;
                }
            }
            let _ = session.close().await;
        });
        Ok(Portal { cmd, triggers })
    }

    pub async fn update(&self, bindings: &Hotkeys) -> Result<()> {
        let (reply, rx) = oneshot::channel();
        self.cmd.send(Cmd::Update(bindings.clone(), reply)).await.map_err(|_| anyhow!("portal task ended"))?;
        rx.await.map_err(|_| anyhow!("portal task ended"))?
    }

    pub fn triggers(&self) -> Vec<(Action, String)> {
        self.triggers.lock().map(|t| t.clone()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xdg_triggers() {
        let t = |s: &str| preferred_trigger(&s.parse().unwrap());
        assert_eq!(t("Super+F9").as_deref(), Some("LOGO+F9"));
        assert_eq!(t("ctrl+shift+space").as_deref(), Some("CTRL+SHIFT+space"));
        assert_eq!(t("Ctrl+Super"), None);
        assert_eq!(t("Fn+V"), None);
    }
}
