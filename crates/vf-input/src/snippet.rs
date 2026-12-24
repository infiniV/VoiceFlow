use crate::keys::{keysym_name, modifier_keysym};
use crate::{Action, bindings_of};
use std::fmt::Write;
use std::path::Path;
use vf_core::{Chord, Compositor, Hotkeys, Key, NamedKey};

#[derive(Debug, Clone, Copy)]
pub enum BindTarget<'a> {
    /// `exe ptt start|stop|toggle` (CONTRACTS §1). Only Hold and Toggle have a CLI verb.
    Exec(&'a Path),
    /// Hyprland's `global` dispatcher for a GlobalShortcuts portal shortcut `<app_id>:<action id>`.
    Global(&'a str),
}

/// Hyprland config dialect: hyprlang `hyprland.conf` up to 0.55, Lua `hyprland.lua` from 0.56.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HyprSyntax {
    Conf,
    Lua,
}

/// One way to physically trigger a chord: `mods` held, then `key` pressed. A release bind on
/// Hyprland also sees `key_mod` held when `key` is itself a modifier.
#[derive(Clone)]
struct Trigger {
    mods: Vec<Key>,
    key: String,
    key_mod: Option<Key>,
}

/// A modifier-only chord gets one trigger per modifier, so either press order works.
fn triggers(chord: &Chord) -> Option<Vec<Trigger>> {
    let mods: Vec<Key> = chord.modifiers().collect();
    if mods.contains(&Key::Fn) {
        return None;
    }
    if let Some(k) = chord.key() {
        let key_mod = match k {
            Key::Named(NamedKey::RightCtrl) => Some(Key::Ctrl),
            Key::Named(NamedKey::RightAlt) => Some(Key::Alt),
            _ => None,
        };
        return Some(vec![Trigger { mods, key: keysym_name(k)?, key_mod }]);
    }
    mods.iter()
        .map(|m| {
            Some(Trigger {
                mods: mods.iter().copied().filter(|o| o != m).collect(),
                key: modifier_keysym(*m)?.to_string(),
                key_mod: Some(*m),
            })
        })
        .collect()
}

struct Line {
    action: Action,
    release: bool,
    cmd: Cmd,
}

enum Cmd {
    Exec(String),
    Global(String),
}

fn lines(bindings: &Hotkeys, target: BindTarget) -> Vec<(Line, Vec<Trigger>)> {
    let mut out = Vec::new();
    for (action, chord) in bindings_of(bindings) {
        let Some(trigs) = triggers(chord) else {
            log::warn!("{chord} cannot be written as a compositor bind; skipped");
            continue;
        };
        let edges: &[(bool, &str)] = match (target, action) {
            (BindTarget::Exec(_), Action::Hold) => &[(false, "start"), (true, "stop")],
            (BindTarget::Exec(_), Action::Toggle) => &[(false, "toggle")],
            (BindTarget::Exec(_), _) => &[],
            (BindTarget::Global(_), Action::Hold | Action::LanguageHold) => &[(false, ""), (true, "")],
            (BindTarget::Global(_), _) => &[(false, "")],
        };
        for &(release, verb) in edges {
            let cmd = match target {
                BindTarget::Exec(exe) => Cmd::Exec(format!("{} ptt {verb}", shell_quote(exe))),
                BindTarget::Global(app) => Cmd::Global(format!("{app}:{}", action.id())),
            };
            out.push((Line { action, release, cmd }, trigs.clone()));
        }
    }
    out
}

fn shell_quote(p: &Path) -> String {
    let s = p.to_string_lossy();
    if s.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c)) {
        s.into_owned()
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

fn description(l: &Line) -> String {
    let what = match (l.action, l.release) {
        (Action::Hold, false) => "dictate (tap or hold)",
        (Action::Hold, true) => "dictation key up",
        (Action::Toggle, _) => "toggle dictation",
        (Action::FixLast, _) => "fix last dictation",
        (Action::PasteLast, _) => "paste last dictation",
        (Action::LanguageHold, false) => "dictate in your second language (tap or hold)",
        (Action::LanguageHold, true) => "second-language key up",
    };
    format!("{}: {what}", vf_core::Profile::current().name)
}

fn hypr_mod(k: Key) -> &'static str {
    match k {
        Key::Ctrl => "CTRL",
        Key::Shift => "SHIFT",
        Key::Alt => "ALT",
        _ => "SUPER",
    }
}

fn lua_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', r"\\").replace('"', "\\\""))
}

/// Hyprland bind lines for every binding that `target` can express.
///
/// Hyprland counts a modifier as held while its own release is matched, so a release bind that names modifiers misses
/// some key orders. For `global` shortcuts the release lines name one key each and ignore modifiers, which reports
/// every order (docs/v2/redo/evidence/dictation-loop/hypr-repro/results.txt). hyprlang's `global` needs none: one
/// `bind` reports both edges, and a `bindr` beside it reports them twice.
pub fn hyprland_snippet(bindings: &Hotkeys, target: BindTarget, syntax: HyprSyntax) -> Option<String> {
    let mut s = String::new();
    for (line, trigs) in lines(bindings, target) {
        let global_release = line.release && matches!(line.cmd, Cmd::Global(_));
        if global_release && syntax == HyprSyntax::Conf {
            continue;
        }
        for t in trigs {
            let mut mods: Vec<Key> = if global_release { vec![] } else { t.mods.clone() };
            if line.release && !global_release {
                mods.extend(t.key_mod);
                mods.sort();
            }
            let mods: Vec<&str> = mods.into_iter().map(hypr_mod).collect();
            match syntax {
                HyprSyntax::Conf => {
                    let kw = if line.release { "bindr" } else { "bind" };
                    let (disp, arg) = match &line.cmd {
                        Cmd::Exec(c) => ("exec", c),
                        Cmd::Global(g) => ("global", g),
                    };
                    let _ = writeln!(s, "{kw} = {}, {}, {disp}, {arg}", mods.join(" "), t.key);
                }
                HyprSyntax::Lua => {
                    let keys = mods.iter().copied().chain([t.key.as_str()]).collect::<Vec<_>>().join(" + ");
                    let disp = match &line.cmd {
                        Cmd::Exec(c) => format!("hl.dsp.exec_cmd({})", lua_str(c)),
                        Cmd::Global(g) => format!("hl.dsp.global({})", lua_str(g)),
                    };
                    let release = match (line.release, global_release) {
                        (false, _) => "",
                        (true, false) => "release = true, ",
                        (true, true) => {
                            "release = true, ignore_mods = true, non_consuming = true, transparent = true, "
                        }
                    };
                    let desc = lua_str(&description(&line));
                    let _ = writeln!(s, "hl.bind({}, {disp}, {{ {release}description = {desc} }})", lua_str(&keys));
                }
            }
        }
    }
    (!s.is_empty()).then_some(s)
}

fn sway_like(bindings: &Hotkeys, exe: &Path, ctrl: &str) -> Option<String> {
    let mut s = String::new();
    for (line, trigs) in lines(bindings, BindTarget::Exec(exe)) {
        let Cmd::Exec(cmd) = &line.cmd else { continue };
        for t in trigs {
            let combo: Vec<&str> = t
                .mods
                .iter()
                .map(|m| match m {
                    Key::Ctrl => ctrl,
                    Key::Shift => "Shift",
                    Key::Alt => "Mod1",
                    _ => "Mod4",
                })
                .chain([t.key.as_str()])
                .collect();
            let release = if line.release { "--release " } else { "" };
            let _ = writeln!(s, "bindsym {release}{} exec {cmd}", combo.join("+"));
        }
    }
    (!s.is_empty()).then_some(s)
}

/// niri 26.04 runs binds on press only, so a hold binding becomes a toggle there.
fn niri(bindings: &Hotkeys, exe: &Path) -> Option<String> {
    let mut body = String::new();
    for (action, chord) in bindings_of(bindings) {
        if !matches!(action, Action::Hold | Action::Toggle) {
            continue;
        }
        let Some(k) = chord.key() else {
            let _ = writeln!(body, "    // {chord}: niri cannot bind a modifier-only chord");
            continue;
        };
        let (Some(key), false) = (keysym_name(k), chord.0.contains(&Key::Fn)) else { continue };
        let combo: Vec<String> = chord
            .modifiers()
            .map(|m| match m {
                Key::Ctrl => "Ctrl".to_string(),
                Key::Shift => "Shift".to_string(),
                Key::Alt => "Alt".to_string(),
                _ => "Super".to_string(),
            })
            .chain([key])
            .collect();
        let exe = exe.to_string_lossy();
        let _ = writeln!(body, "    {} {{ spawn {} \"ptt\" \"toggle\"; }}", combo.join("+"), lua_str(&exe));
    }
    (!body.is_empty()).then(|| format!("binds {{\n{body}}}\n"))
}

pub fn compositor_snippet(compositor: &Compositor, bindings: &Hotkeys, exe: &Path) -> Option<String> {
    match compositor {
        Compositor::Hyprland => {
            let conf = hyprland_snippet(bindings, BindTarget::Exec(exe), HyprSyntax::Conf)?;
            let lua = hyprland_snippet(bindings, BindTarget::Exec(exe), HyprSyntax::Lua)?;
            Some(format!(
                "# Hyprland 0.55 and older: add to hyprland.conf\n{conf}\n-- Hyprland 0.56 and newer: add to hyprland.lua\n{lua}"
            ))
        }
        Compositor::Sway => sway_like(bindings, exe, "Ctrl"),
        Compositor::Niri => niri(bindings, exe),
        Compositor::Other(wm) if wm.eq_ignore_ascii_case("i3") => sway_like(bindings, exe, "Control"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vf_core::MethodPref;

    fn bindings() -> Hotkeys {
        Hotkeys {
            hold: Some("Ctrl+Super".parse().unwrap()),
            toggle: Some("Super+F9".parse().unwrap()),
            fix_last: Some("Super+Shift+F".parse().unwrap()),
            paste_last: Some("Fn+V".parse().unwrap()),
            language_hold: None,
            method: MethodPref::Auto,
        }
    }

    fn key_hold() -> Hotkeys {
        Hotkeys { hold: Some("Super+F10".parse().unwrap()), toggle: None, ..bindings() }
    }

    fn golden(name: &str, actual: &str) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(name);
        if std::env::var_os("UPDATE_GOLDEN").is_some() {
            std::fs::write(&path, actual).unwrap();
        }
        // The goldens hold what an installed VoiceFlow says; tests run as a dev or test build.
        let actual = actual.replace(&format!("{}:", vf_core::Profile::current().name), "VoiceFlow:");
        let expected = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(actual, expected, "{name} differs; rerun with UPDATE_GOLDEN=1 after checking the diff");
    }

    const EXE: &str = "/usr/bin/voiceflow";

    #[test]
    fn hyprland_golden() {
        let s = compositor_snippet(&Compositor::Hyprland, &bindings(), Path::new(EXE)).unwrap();
        golden("hyprland.txt", &s);
    }

    #[test]
    fn hyprland_key_hold_golden() {
        let s = compositor_snippet(&Compositor::Hyprland, &key_hold(), Path::new(EXE)).unwrap();
        golden("hyprland-key-hold.txt", &s);
    }

    #[test]
    fn hyprland_global_golden() {
        let app = "io.github.infiniv.VoiceFlow";
        let conf = hyprland_snippet(&bindings(), BindTarget::Global(app), HyprSyntax::Conf).unwrap();
        let lua = hyprland_snippet(&bindings(), BindTarget::Global(app), HyprSyntax::Lua).unwrap();
        golden("hyprland-global.txt", &format!("{conf}\n{lua}"));
    }

    #[test]
    fn hyprland_language_hold_golden() {
        let b = Hotkeys { language_hold: Some("Ctrl+Alt".parse().unwrap()), ..bindings() };
        let app = "io.github.infiniv.VoiceFlow";
        let conf = hyprland_snippet(&b, BindTarget::Global(app), HyprSyntax::Conf).unwrap();
        let lua = hyprland_snippet(&b, BindTarget::Global(app), HyprSyntax::Lua).unwrap();
        golden("hyprland-language-hold.txt", &format!("{conf}\n{lua}"));
        // The CLI has no language flag, so exec binds leave the language key out.
        let exec = compositor_snippet(&Compositor::Hyprland, &b, Path::new(EXE)).unwrap();
        assert_eq!(exec, compositor_snippet(&Compositor::Hyprland, &bindings(), Path::new(EXE)).unwrap());
    }

    #[test]
    fn sway_golden() {
        let s = compositor_snippet(&Compositor::Sway, &bindings(), Path::new(EXE)).unwrap();
        golden("sway.txt", &s);
    }

    #[test]
    fn i3_golden() {
        let s = compositor_snippet(&Compositor::Other("i3".into()), &bindings(), Path::new(EXE)).unwrap();
        golden("i3.txt", &s);
    }

    #[test]
    fn niri_golden() {
        let s = compositor_snippet(&Compositor::Niri, &key_hold(), Path::new(EXE)).unwrap();
        let s2 = compositor_snippet(&Compositor::Niri, &bindings(), Path::new(EXE)).unwrap();
        golden("niri.txt", &format!("{s}\n{s2}"));
    }

    #[test]
    fn language_hold_binds_press_and_release_globally_but_not_as_exec() {
        let b = Hotkeys { language_hold: Some("Super+E".parse().unwrap()), ..bindings() };
        let app = "io.github.infiniv.VoiceFlow";
        let conf = hyprland_snippet(&b, BindTarget::Global(app), HyprSyntax::Conf).unwrap();
        let cmd: Vec<&str> = conf.lines().filter(|l| l.contains(":hold-language")).collect();
        assert_eq!(cmd.len(), 1, "one hyprlang global bind reports both edges: {conf}");
        let lua = hyprland_snippet(&b, BindTarget::Global(app), HyprSyntax::Lua).unwrap();
        assert_eq!(lua.lines().filter(|l| l.contains(":hold-language")).count(), 2, "{lua}");
        let exec = compositor_snippet(&Compositor::Sway, &b, Path::new(EXE)).unwrap();
        let plain = compositor_snippet(&Compositor::Sway, &bindings(), Path::new(EXE)).unwrap();
        assert_eq!(exec, plain);
    }

    #[test]
    fn quotes_paths_with_spaces() {
        let b = Hotkeys { hold: None, ..bindings() };
        let s = compositor_snippet(&Compositor::Sway, &b, Path::new("/opt/Voice Flow/voiceflow")).unwrap();
        assert_eq!(s, "bindsym Mod4+F9 exec '/opt/Voice Flow/voiceflow' ptt toggle\n");
    }

    #[test]
    fn no_snippet_where_settings_ui_is_the_way() {
        for c in [Compositor::Gnome, Compositor::Kde, Compositor::Cosmic, Compositor::Other("xfwm4".into())] {
            assert_eq!(compositor_snippet(&c, &bindings(), Path::new(EXE)), None);
        }
        let empty = Hotkeys {
            hold: None,
            toggle: None,
            fix_last: None,
            paste_last: None,
            language_hold: None,
            method: MethodPref::Auto,
        };
        assert_eq!(compositor_snippet(&Compositor::Sway, &empty, Path::new(EXE)), None);
    }
}
