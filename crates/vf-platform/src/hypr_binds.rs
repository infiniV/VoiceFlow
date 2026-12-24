//! Read-only check of the user's Hyprland binds for VoiceFlow's portal hold shortcut (`hyprctl binds -j`).

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The GlobalShortcuts id VoiceFlow registers for the hold key (app id + action id).
pub const HOLD_SHORTCUT: &str = "io.github.infiniv.VoiceFlow:hold";
/// Our snippet's bind descriptions start with this. Lua binds (Hyprland 0.56+) show `"dispatcher": "__lua"` and
/// an opaque `arg`, so the description is the only trace of the target there.
const DESCRIPTION_PREFIX: &str = "VoiceFlow:";

/// Which halves of the hold bind exist.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HoldBinds {
    pub press: bool,
    pub release: bool,
}

impl HoldBinds {
    pub fn any(self) -> bool {
        self.press || self.release
    }
}

/// Parses `hyprctl binds -j`. Unparseable output reads as no binds.
pub fn parse(json: &str) -> HoldBinds {
    let Ok(serde_json::Value::Array(binds)) = serde_json::from_str::<serde_json::Value>(json) else {
        return HoldBinds::default();
    };
    let mut out = HoldBinds::default();
    for b in &binds {
        let s = |k: &str| b.get(k).and_then(|v| v.as_str()).unwrap_or_default();
        let targets_us = (s("dispatcher") == "global" && s("arg").trim() == HOLD_SHORTCUT)
            || s("description").trim_start().starts_with(DESCRIPTION_PREFIX);
        if !targets_us {
            continue;
        }
        if b.get("release").and_then(|v| v.as_bool()).unwrap_or(false) {
            out.release = true;
        } else {
            out.press = true;
        }
    }
    out
}

/// Runs `hyprctl binds -j` (read-only, no prompts) with a 500 ms cap. None when Hyprland can't be asked.
pub fn query() -> Option<HoldBinds> {
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    let mut child = Command::new("hyprctl")
        .args(["binds", "-j"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // Drain stdout while waiting: the JSON is larger than a pipe buffer, so hyprctl blocks until it is read.
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut out = String::new();
        std::io::Read::read_to_string(&mut stdout, &mut out).ok().map(|_| out)
    });
    let deadline = Instant::now() + Duration::from_millis(500);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) | Err(_) => return None,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                log::warn!("hyprctl binds -j took over 500 ms; skipping the bind check");
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    Some(parse(&reader.join().ok()??))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_lua_binds_by_description_and_classic_binds_by_target() {
        // Trimmed from a live Hyprland 0.56 `hyprctl binds -j` with the System check snippet applied.
        let lua = r#"[
          {"release": false, "key": "XF86AudioRaiseVolume", "description": "Volume up", "dispatcher": "__lua", "arg": "6"},
          {"release": false, "modmask": 4, "key": "Super_L", "description": "VoiceFlow: hold to dictate", "dispatcher": "__lua", "arg": "200"},
          {"release": true, "modmask": 4, "key": "Super_L", "description": "VoiceFlow: release", "dispatcher": "__lua", "arg": "180"}
        ]"#;
        assert_eq!(parse(lua), HoldBinds { press: true, release: true });
        let classic = r#"[{"release": false, "description": "", "dispatcher": "global", "arg": "io.github.infiniv.VoiceFlow:hold"}]"#;
        assert_eq!(parse(classic), HoldBinds { press: true, release: false });
        let other = r#"[{"release": false, "description": "", "dispatcher": "global", "arg": "com.other:hold"}]"#;
        assert!(!parse(other).any());
        assert!(!parse("not json").any());
    }
}
