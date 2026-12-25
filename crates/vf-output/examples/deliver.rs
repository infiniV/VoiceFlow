//! Live check: `deliver [--inject vk,uinput,portal,xtest,wtype] [--chord shift-insert|ctrl-v|ctrl-shift-v] [--bench N]
//! [--after MS] TEXT`. Waits, then delivers TEXT to the window that has the focus and prints how it went and how long it
//! took. `--bench` does it N times and fails unless every one was sent.
#![allow(clippy::print_stdout, clippy::print_stderr, reason = "command-line example: output is the point")]

use std::time::{Duration, Instant};

use vf_core::{Capabilities, ClipboardMethod, Compositor, Delivery, InjectMethod, OverlayMethod, PasteChord, Session};
use vf_output::Output;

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
    let (mut chord, mut bench, mut after, mut text) = (PasteChord::Auto, 1usize, 3000u64, None);
    while let Some(a) = args.next() {
        let mut value = || args.next().unwrap_or_default();
        match a.as_str() {
            "--inject" => {
                inject = value()
                    .split(',')
                    .map(|m| match m {
                        "vk" => InjectMethod::VirtualKeyboard,
                        "uinput" => InjectMethod::Uinput,
                        "portal" => InjectMethod::RemoteDesktop,
                        "xtest" => InjectMethod::XTest,
                        "wtype" => InjectMethod::WtypeBin,
                        other => panic!("unknown injector {other}"),
                    })
                    .collect()
            }
            "--chord" => {
                chord = match value().as_str() {
                    "ctrl-v" => PasteChord::CtrlV,
                    "ctrl-shift-v" => PasteChord::CtrlShiftV,
                    "shift-insert" => PasteChord::ShiftInsert,
                    other => panic!("unknown chord {other}"),
                }
            }
            "--bench" => bench = value().parse()?,
            "--after" => after = value().parse()?,
            _ => text = Some(a),
        }
    }
    let text = text.expect("usage: deliver [options] TEXT");
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let caps = Capabilities {
        os: vf_core::Os::Linux,
        session: if wayland {
            Session::Wayland { compositor: Compositor::Hyprland }
        } else {
            Session::X11 { wm: None }
        },
        flatpak: false,
        hotkey: vec![],
        inject,
        clipboard: vec![if wayland { ClipboardMethod::DataControl } else { ClipboardMethod::X11 }],
        overlay: OverlayMethod::LayerShell,
        tray: true,
        loopback: true,
    };
    let settings = vf_core::Output { chord, ..Default::default() };
    let output = Output::new(&caps, std::sync::Arc::new(vf_output::Forgets));
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    rt.block_on(async {
        tokio::time::sleep(Duration::from_millis(after)).await;
        let target = output.focused();
        println!("target {:?}, ladder {:?}", target.as_ref().map(|w| (&w.id, &w.app)), output.ladder());
        let mut ms = Vec::new();
        for i in 0..bench {
            let t = Instant::now();
            let d = output.deliver(&text, target.as_ref(), &settings).await?;
            ms.push(t.elapsed().as_secs_f64() * 1e3);
            println!("{i}: {d:?} {:.1} ms", ms[i]);
            anyhow::ensure!(matches!(d, Delivery::Pasted { .. } | Delivery::Sent { .. }), "stopped at {i}");
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        ms.sort_by(f64::total_cmp);
        println!("{bench} sent, p50 {:.1} ms, max {:.1} ms", ms[bench / 2], ms[bench - 1]);
        // The process holds the clipboard: give it back before leaving.
        tokio::time::sleep(Duration::from_millis(1600)).await;
        anyhow::Ok(())
    })
}
