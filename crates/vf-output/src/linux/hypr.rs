//! Hyprland's request socket: which window has the focus, and keys sent to one window without moving the focus.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, ensure};
use vf_core::{AppId, InjectMethod, PasteChord, Result};

use super::keys::{Key, chord_keys};
use crate::Window;
use crate::pipeline::Desktop;

const TIMEOUT: Duration = Duration::from_millis(300);

pub(crate) struct Hyprland {
    socket: PathBuf,
}

impl Hyprland {
    /// `None` when this is not a Hyprland session.
    pub fn find() -> Option<Hyprland> {
        let instance = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
        let run = std::env::var_os("XDG_RUNTIME_DIR")?;
        let socket = PathBuf::from(run).join("hypr").join(instance).join(".socket.sock");
        socket.exists().then_some(Hyprland { socket })
    }

    /// `Ok(None)`: the request went out and no answer came.
    fn ask(&self, request: &str) -> Result<Option<String>> {
        let mut s = UnixStream::connect(&self.socket).context("Hyprland does not answer")?;
        s.set_read_timeout(Some(TIMEOUT))?;
        s.set_write_timeout(Some(TIMEOUT))?;
        s.write_all(request.as_bytes())?;
        let mut answer = String::new();
        Ok(s.read_to_string(&mut answer).ok().map(|_| answer))
    }
}

fn parse_window(json: &str) -> Option<Window> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let id = v["address"].as_str()?.to_owned();
    let app = v["class"].as_str().filter(|c| !c.is_empty()).map(|c| AppId(c.into()));
    let pid = v["pid"].as_u64().and_then(|p| u32::try_from(p).ok());
    Some(Window { id, app, pid })
}

/// The request for Hyprland 0.56 and later, whose dispatchers are Lua, and the one for older versions.
fn requests(window: &str, chord: PasteChord) -> [String; 2] {
    let (mods, key) = chord_keys(chord);
    let mods: Vec<&str> = mods.iter().map(|m| if *m == Key::Shift { "SHIFT" } else { "CTRL" }).collect();
    let (mods, key) = (mods.join(" "), if key == Key::Insert { "Insert" } else { "V" });
    [
        format!(
            "/dispatch hl.dsp.send_shortcut({{ mods = \"{mods}\", key = \"{key}\", window = \"address:{window}\" }})"
        ),
        format!("/dispatch sendshortcut {mods},{key},address:{window}"),
    ]
}

impl Desktop for Hyprland {
    fn focused(&self) -> Option<Window> {
        parse_window(&self.ask("j/activewindow").ok()??)
    }

    fn reaches_any_window(&self) -> bool {
        true
    }

    fn paste_into(&self, window: &Window, chord: PasteChord) -> Result<InjectMethod> {
        let hex = window.id.strip_prefix("0x").is_some_and(|h| h.bytes().all(|b| b.is_ascii_hexdigit()));
        ensure!(hex, "not a window address");
        let mut answers = Vec::new();
        for request in requests(&window.id, chord) {
            // With no answer the keys may have gone out. Sending them again would paste twice; the read will tell.
            let Some(answer) = self.ask(&request)? else { return Ok(InjectMethod::HyprlandShortcut) };
            if answer.trim() == "ok" {
                return Ok(InjectMethod::HyprlandShortcut);
            }
            answers.push(answer);
        }
        anyhow::bail!("Hyprland refused: {}", answers.join("; "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;
    use std::sync::{Arc, Mutex};

    /// A Hyprland that gives `answers` in turn (`None`: it hangs), and what it was asked.
    fn fake(name: &str, answers: Vec<Option<&'static str>>) -> (Hyprland, Arc<Mutex<Vec<String>>>) {
        let socket = std::env::temp_dir().join(format!("vf-hypr-{}-{name}.sock", std::process::id()));
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).unwrap();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (log, path) = (asked.clone(), socket.clone());
        std::thread::spawn(move || {
            let mut hung = Vec::new();
            for answer in answers {
                let (mut s, _) = listener.accept().unwrap();
                let mut buf = [0u8; 1024];
                let n = s.read(&mut buf).unwrap();
                log.lock().unwrap().push(String::from_utf8_lossy(&buf[..n]).into_owned());
                match answer {
                    Some(a) => s.write_all(a.as_bytes()).unwrap(),
                    None => hung.push(s),
                }
            }
            std::thread::sleep(TIMEOUT * 2);
            let _ = std::fs::remove_file(path);
        });
        (Hyprland { socket }, asked)
    }

    fn window(id: &str) -> Window {
        Window { id: id.into(), app: None, pid: None }
    }

    #[test]
    fn names_the_focused_window() {
        let json = r#"{ "address": "0x55aa", "class": "foot", "pid": 4711, "title": "private" }"#;
        let (h, asked) = fake("focus", vec![Some(json), Some("{}")]);
        assert_eq!(h.focused(), Some(Window { id: "0x55aa".into(), app: Some(AppId("foot".into())), pid: Some(4711) }));
        assert_eq!(h.focused(), None, "an empty workspace");
        assert_eq!(asked.lock().unwrap()[0], "j/activewindow");
    }

    #[test]
    fn sends_the_chord_to_one_window() {
        let (h, asked) = fake("new", vec![Some("ok")]);
        h.paste_into(&window("0x55aa"), PasteChord::CtrlShiftV).unwrap();
        let want = r#"/dispatch hl.dsp.send_shortcut({ mods = "CTRL SHIFT", key = "V", window = "address:0x55aa" })"#;
        assert_eq!(*asked.lock().unwrap(), [want]);
    }

    #[test]
    fn an_older_hyprland_gets_its_own_words() {
        let (h, asked) = fake("old", vec![Some("Invalid dispatcher"), Some("ok")]);
        h.paste_into(&window("0x55aa"), PasteChord::ShiftInsert).unwrap();
        assert_eq!(asked.lock().unwrap()[1], "/dispatch sendshortcut SHIFT,Insert,address:0x55aa");
    }

    #[test]
    fn a_refusal_is_an_error_and_silence_is_not_sent_twice() {
        let (h, _) = fake("no", vec![Some("no window"), Some("no window")]);
        assert!(h.paste_into(&window("0x55aa"), PasteChord::CtrlV).is_err());
        let (h, asked) = fake("hang", vec![None]);
        assert!(h.paste_into(&window("0x55aa"), PasteChord::CtrlV).is_ok());
        assert_eq!(asked.lock().unwrap().len(), 1);
        assert!(h.paste_into(&window("0x1\" })"), PasteChord::CtrlV).is_err(), "only an address goes into the request");
    }
}
