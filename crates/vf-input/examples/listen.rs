//! `cargo run -p vf-input --example listen -- [direct|portal|evdev|x11|mac|win] [seconds] [hold chord]`
//!
//! Registers Hold (Ctrl+Super unless a chord is given) and Toggle = Super+F9 on one backend, prints what the backend
//! bound, the Hyprland lines that route keys to it, and every event until the timeout.
#![allow(clippy::print_stdout, clippy::print_stderr, reason = "command-line example: output is the point")]

use std::path::Path;
use std::time::Duration;
use vf_core::{Capabilities, Compositor, HotkeyMethod, Hotkeys, MethodPref, Os, OverlayMethod, Session};
use vf_input::{BindTarget, HyprSyntax, app_id};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let method = match args.first().map(String::as_str).unwrap_or("portal") {
        "direct" => HotkeyMethod::WaylandHotkey,
        "portal" => HotkeyMethod::Portal,
        "evdev" => HotkeyMethod::Evdev,
        "x11" => HotkeyMethod::X11,
        "mac" => HotkeyMethod::MacEventTap,
        "win" => HotkeyMethod::WinHook,
        other => anyhow::bail!("unknown method {other}"),
    };
    let secs: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(30);
    let bindings = Hotkeys {
        hold: Some(args.get(2).map_or("Ctrl+Super", String::as_str).parse()?),
        toggle: Some("Super+F9".parse()?),
        fix_last: None,
        paste_last: None,
        language_hold: None,
        method: MethodPref::Force(method),
    };
    let caps = Capabilities {
        os: Os::Linux,
        session: Session::Wayland { compositor: Compositor::Hyprland },
        flatpak: false,
        // Beside the direct way, the portal carries lines from the settings file.
        hotkey: if method == HotkeyMethod::WaylandHotkey { vec![method, HotkeyMethod::Portal] } else { vec![method] },
        inject: vec![],
        clipboard: vec![],
        overlay: OverlayMethod::None,
        tray: false,
        loopback: false,
    };
    let (tx, mut rx) = tokio::sync::mpsc::channel(32);
    let handle = vf_input::start(&caps, &bindings.method, &bindings, tx).await?;
    println!("method: {:?}", handle.method());
    for (action, trigger) in handle.triggers() {
        println!("bound: {} ({action:?}) -> {trigger:?}", action.id());
    }
    println!("reach: {:?}", handle.reach());
    if method == HotkeyMethod::Portal {
        println!("\nHyprland >= 0.56 (hyprland.lua):");
        print!("{}", vf_input::hyprland_snippet(&bindings, BindTarget::Global(app_id()), HyprSyntax::Lua).unwrap());
        println!("\nHyprland <= 0.55 (hyprland.conf):");
        print!("{}", vf_input::hyprland_snippet(&bindings, BindTarget::Global(app_id()), HyprSyntax::Conf).unwrap());
    }
    println!("\ncompositor-bind fallback:");
    let snippet = vf_input::compositor_snippet(&Compositor::Hyprland, &bindings, Path::new("/usr/bin/voiceflow"));
    print!("{}", snippet.unwrap_or_default());
    println!("\nlistening {secs} s");
    let deadline = tokio::time::sleep(Duration::from_secs(secs));
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            Some(ev) = rx.recv() => println!("event: {ev:?}"),
            _ = &mut deadline => break,
        }
    }
    Ok(())
}
