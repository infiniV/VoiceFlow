//! `cargo run -p vf-audio --example open-time -- [times] [pause_secs] [device-key]`: how long a closed microphone takes to
//! its first sample that is not digital zero, as `Mics` counts it. The pause lets the sound server suspend the device.
#![allow(clippy::print_stdout, reason = "command-line example: output is the point")]

use std::time::{Duration, Instant};
use vf_audio::first_word::SLOWEST_OPEN_MS;
use vf_audio::{MicSource, list_mics};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let times: usize = args.next().as_deref().unwrap_or("20").parse()?;
    let pause = Duration::from_secs(args.next().as_deref().unwrap_or("10").parse()?);
    let key = args.next();
    let mics = list_mics()?;
    for (d, link) in &mics {
        println!("{} {link:?} {}{}", d.key.0, d.name, if d.is_default { " (the system's)" } else { "" });
    }
    let wanted = |k: &str, is_default: bool| key.as_deref().map_or(is_default, |want| want == k);
    let (info, _) = mics
        .into_iter()
        .find(|(d, _)| wanted(&d.key.0, d.is_default))
        .ok_or_else(|| anyhow::anyhow!("no such microphone"))?;
    println!("opening {}", info.name);
    let mut took = Vec::new();
    for _ in 0..times {
        let asked = Instant::now();
        let mic = MicSource::open_exact(info.clone())?;
        while mic.first_sound().is_none() && asked.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(1));
        }
        match mic.first_sound() {
            Some(t) => took.push(t.saturating_duration_since(asked).as_millis() as u64),
            None => println!("no sound within 5 s: is it muted?"),
        }
        drop(mic);
        std::thread::sleep(pause);
    }
    took.sort_unstable();
    println!("ms, fastest first: {took:?}");
    let slowest = took.last().copied().unwrap_or(u64::MAX);
    println!("{}", if slowest <= SLOWEST_OPEN_MS { "fast enough to close when idle" } else { "stays open: too slow" });
    Ok(())
}
