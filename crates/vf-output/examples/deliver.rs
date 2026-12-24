//! Live check: `deliver -- [--inject vk,uinput,xtest,wtype] [--chord shift-insert|ctrl-v|ctrl-shift-v]
//! [--bench N] [--hold MS] [--type] [--dry-run] TEXT`. Prints the delivery, both selections before and 2 s after,
//! and timings. `--type` delivers in "Type it out" mode; `--dry-run` only prints the typing keymaps and key codes,
//! sending nothing.
#![allow(clippy::print_stdout, clippy::print_stderr, reason = "command-line example: output is the point")]

use std::process::Command;
use std::time::{Duration, Instant};

use vf_core::{Capabilities, ClipboardMethod, Compositor, InjectMethod, OverlayMethod, PasteChord, Session};
use vf_output::{Output, focused_app};

fn selection(primary: bool) -> String {
    let mut cmd = Command::new("wl-paste");
    cmd.arg("-n");
    if primary {
        cmd.arg("-p");
    }
    match cmd.output() {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).into_owned(),
        Ok(o) => format!("<empty: {}>", String::from_utf8_lossy(&o.stderr).trim()),
        Err(e) => format!("<wl-paste failed: {e}>"),
    }
}

fn active_address() -> String {
    let out = Command::new("hyprctl").args(["activewindow", "-j"]).output().map(|o| o.stdout).unwrap_or_default();
    let out = String::from_utf8_lossy(&out);
    out.split("\"address\": \"").nth(1).and_then(|r| r.split('"').next()).unwrap_or_default().to_owned()
}

fn ensure_focus(addr: &str) -> bool {
    for _ in 0..20 {
        if active_address() == addr {
            return true;
        }
        let dispatch = format!("hl.dsp.focus({{ window = \"address:{addr}\" }})");
        let _ = Command::new("hyprctl").args(["dispatch", &dispatch]).output();
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

fn hex(s: &str) -> String {
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

struct StderrLog;

impl log::Log for StderrLog {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, r: &log::Record) {
        if r.target().starts_with("vf_output") {
            eprintln!("[{}] {}", r.level(), r.args());
        }
    }
    fn flush(&self) {}
}

fn main() -> anyhow::Result<()> {
    log::set_logger(&StderrLog).map(|()| log::set_max_level(log::LevelFilter::Debug)).ok();
    let mut args = std::env::args().skip(1);
    let mut inject = vec![InjectMethod::VirtualKeyboard, InjectMethod::Uinput, InjectMethod::WtypeBin];
    let mut chord = PasteChord::Auto;
    let mut bench = 0usize;
    let mut hold = 2000u64;
    let mut text = None;
    let mut expect: Option<String> = None;
    let mut mode = vf_core::OutputMode::Paste;
    let mut dry_run = false;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--inject" => {
                inject = args
                    .next()
                    .unwrap_or_default()
                    .split(',')
                    .map(|m| match m {
                        "vk" => InjectMethod::VirtualKeyboard,
                        "uinput" => InjectMethod::Uinput,
                        "xtest" => InjectMethod::XTest,
                        "wtype" => InjectMethod::WtypeBin,
                        other => panic!("unknown injector {other}"),
                    })
                    .collect()
            }
            "--chord" => {
                chord = match args.next().as_deref() {
                    Some("ctrl-v") => PasteChord::CtrlV,
                    Some("ctrl-shift-v") => PasteChord::CtrlShiftV,
                    _ => PasteChord::ShiftInsert,
                }
            }
            "--bench" => bench = args.next().and_then(|n| n.parse().ok()).unwrap_or(20),
            "--expect-addr" => expect = args.next(),
            "--type" => mode = vf_core::OutputMode::Type,
            "--dry-run" => dry_run = true,
            "--hold" => hold = args.next().and_then(|n| n.parse().ok()).unwrap_or(2000),
            _ => text = Some(a),
        }
    }
    let text = text.expect("usage: deliver [options] TEXT");
    if dry_run {
        #[cfg(target_os = "linux")]
        for (i, chunk) in vf_output::typing_plan(&text).iter().enumerate() {
            println!("chunk {i}: {} keys, evdev codes {:?}\n{}", chunk.keysyms.len(), chunk.keys, chunk.keymap);
        }
        #[cfg(not(target_os = "linux"))]
        println!("typing keymaps are Linux-only");
        println!("dry run: no keys sent");
        return Ok(());
    }
    let caps = Capabilities {
        os: vf_core::Os::Linux,
        session: Session::Wayland { compositor: Compositor::Hyprland },
        flatpak: false,
        hotkey: vec![],
        inject,
        clipboard: vec![ClipboardMethod::DataControl],
        overlay: OverlayMethod::LayerShell,
        tray: true,
        loopback: true,
    };
    let settings = vf_core::Output { chord, mode, ..Default::default() };
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    rt.block_on(async {
        let t = Instant::now();
        let app = focused_app();
        println!("focused_app: {app:?} ({:.1} ms)", t.elapsed().as_secs_f64() * 1e3);
        if bench > 0 {
            let output = Output::new(&caps).with_grace(Duration::ZERO);
            println!("ladder: {:?}", output.ladder());
            let mut ms = Vec::new();
            for i in 0..bench {
                Command::new("wl-copy").arg(format!("prev-{i}")).status()?;
                tokio::time::sleep(Duration::from_millis(100)).await;
                if let Some(addr) = &expect
                    && !ensure_focus(addr)
                {
                    anyhow::bail!("lost focus to {}", active_address());
                }
                let t = Instant::now();
                let d = output.deliver(&text, app.as_ref(), &settings).await?;
                ms.push(t.elapsed().as_secs_f64() * 1e3);
                println!("run {i}: {d:?} {:.2} ms", ms[i]);
                tokio::time::sleep(Duration::from_millis(400)).await;
                let after = selection(false);
                if after != format!("prev-{i}") {
                    println!("run {i}: clipboard after restore = {after:?}");
                }
            }
            let mut sorted = ms.clone();
            sorted.sort_by(f64::total_cmp);
            let pct = |p: f64| sorted[((sorted.len() - 1) as f64 * p).round() as usize];
            println!(
                "deliver_ms n={} min={:.2} p50={:.2} p90={:.2} max={:.2}",
                sorted.len(),
                sorted[0],
                pct(0.5),
                pct(0.9),
                sorted[sorted.len() - 1]
            );
            return Ok(());
        }
        let output = Output::new(&caps);
        println!("ladder: {:?}", output.ladder());
        let before = (selection(false), selection(true));
        println!("before clipboard={:?} hex={}", before.0, hex(&before.0));
        println!("before primary={:?}", before.1);
        let t = Instant::now();
        let d = output.deliver(&text, app.as_ref(), &settings).await?;
        println!("delivery: {d:?} in {:.1} ms (incl. 150 ms grace)", t.elapsed().as_secs_f64() * 1e3);
        tokio::time::sleep(Duration::from_millis(hold)).await;
        let after = (selection(false), selection(true));
        println!("after clipboard={:?} hex={}", after.0, hex(&after.0));
        println!("after primary={:?}", after.1);
        println!("clipboard restored: {}", before.0 == after.0);
        println!("primary restored: {}", before.1 == after.1);
        anyhow::Ok(())
    })
}
