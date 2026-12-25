//! Read-only check of the user's Hyprland binds for VoiceFlow's portal hold shortcut (`hyprctl binds -j`).

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// What the user's binds tell us about the key coming up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum KeyUp {
    #[default]
    Never,
    /// A Lua release bind that names modifiers: Hyprland skips it in some or all key orders.
    Sometimes,
    Always,
}

/// Which halves of the hold bind exist.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HoldBinds {
    pub press: bool,
    pub release: KeyUp,
}

impl HoldBinds {
    pub fn any(self) -> bool {
        self.press || self.release != KeyUp::Never
    }
}

/// Finds this profile's binds in `hyprctl binds -j`. Unparseable output reads as no binds.
pub fn parse(json: &str) -> HoldBinds {
    let me = vf_core::Profile::current();
    parse_for(me.name, &me.app_id, json)
}

fn parse_for(name: &str, app_id: &str, json: &str) -> HoldBinds {
    // The GlobalShortcuts id of the hold key (app id + action id).
    let hold = format!("{}:hold", app_id);
    // Our snippet's bind descriptions start with this. Lua binds (Hyprland 0.56+) show `"dispatcher": "__lua"` and an
    // opaque `arg`, so the description is the only trace of the target there.
    let ours = format!("{}:", name);
    let Ok(serde_json::Value::Array(binds)) = serde_json::from_str::<serde_json::Value>(json) else {
        return HoldBinds::default();
    };
    let mut out = HoldBinds::default();
    for b in &binds {
        let s = |k: &str| b.get(k).and_then(|v| v.as_str()).unwrap_or_default();
        if s("dispatcher") == "global" && s("arg").trim() == hold {
            // hyprlang's `global` reports both edges from one bind.
            out = HoldBinds { press: true, release: KeyUp::Always };
        } else if !s("description").trim_start().starts_with(&ours) {
            continue;
        } else if b.get("release").and_then(|v| v.as_bool()).unwrap_or(false) {
            let modmask = b.get("modmask").and_then(|v| v.as_u64()).unwrap_or(0);
            let names_modifiers = modmask & !own_modifier(s("key")) != 0;
            out.release = out.release.max(if names_modifiers { KeyUp::Sometimes } else { KeyUp::Always });
        } else {
            out.press = true;
        }
    }
    out
}

/// The bit a modifier key adds to its own bind from Hyprland 0.57 on: a line for `Super_L` alone reads as modmask 64.
fn own_modifier(key: &str) -> u64 {
    match key.to_ascii_lowercase().trim_end_matches(['l', 'r']) {
        "shift_" => 1,
        "control_" => 4,
        "alt_" => 8,
        "super_" => 64,
        _ => 0,
    }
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

    fn parse(json: &str) -> HoldBinds {
        parse_for("VoiceFlow", "io.github.infiniv.VoiceFlow", json)
    }

    #[test]
    fn binds_of_another_profile_are_not_ours() {
        let theirs = r#"[{"description": "VoiceFlow: dictate", "dispatcher": "__lua"},
          {"description": "", "dispatcher": "global", "arg": "io.github.infiniv.VoiceFlow:hold"}]"#;
        assert!(parse(theirs).any());
        assert!(!parse_for("VoiceFlow Dev", "io.github.infiniv.VoiceFlow.Dev", theirs).any());
    }

    #[test]
    fn finds_lua_binds_by_description_and_classic_binds_by_target() {
        // Trimmed from a live Hyprland 0.56 `hyprctl binds -j` with the System check snippet applied.
        let lua = r#"[
          {"release": false, "key": "XF86AudioRaiseVolume", "description": "Volume up", "dispatcher": "__lua", "arg": "6"},
          {"release": false, "modmask": 4, "key": "Super_L", "description": "VoiceFlow: hold to dictate", "dispatcher": "__lua", "arg": "200"},
          {"release": true, "modmask": 4, "key": "Super_L", "description": "VoiceFlow: release", "dispatcher": "__lua", "arg": "180"}
        ]"#;
        assert_eq!(parse(lua), HoldBinds { press: true, release: KeyUp::Sometimes }, "the release names Ctrl");
        let safe = lua.replace(r#""release": true, "modmask": 4"#, r#""release": true, "modmask": 0"#);
        assert_eq!(parse(&safe), HoldBinds { press: true, release: KeyUp::Always });
        let safe_057 = lua.replace(r#""release": true, "modmask": 4"#, r#""release": true, "modmask": 64"#);
        assert_eq!(parse(&safe_057), HoldBinds { press: true, release: KeyUp::Always }, "Super_L names only itself");
        let lossy_057 = lua.replace(r#""modmask": 4"#, r#""modmask": 68"#);
        assert_eq!(parse(&lossy_057), HoldBinds { press: true, release: KeyUp::Sometimes });
        let press_only = lua.replace(r#""release": true"#, r#""release": false"#);
        assert_eq!(parse(&press_only), HoldBinds { press: true, release: KeyUp::Never });
        let classic = r#"[{"release": false, "description": "", "dispatcher": "global", "arg": "io.github.infiniv.VoiceFlow:hold"}]"#;
        assert_eq!(parse(classic), HoldBinds { press: true, release: KeyUp::Always });
        let other = r#"[{"release": false, "description": "", "dispatcher": "global", "arg": "com.other:hold"}]"#;
        assert!(!parse(other).any());
        assert!(!parse("not json").any());
    }
}
