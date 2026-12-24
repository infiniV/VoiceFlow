//! `cargo run -p vf-audio --example devices -- [watch_secs]`: lists devices, then prints hotplug changes.
#![allow(clippy::print_stdout, clippy::print_stderr, reason = "command-line example: output is the point")]

use std::time::Duration;

fn main() -> anyhow::Result<()> {
    let secs: u64 = std::env::args().nth(1).as_deref().unwrap_or("0").parse()?;
    for d in vf_audio::list_devices()? {
        println!("{:?} default={} {:?} {}", d.kind, d.is_default, d.key.0, d.name);
    }
    let _watch = vf_audio::watch_devices(Box::new(|list| {
        let keys: Vec<_> = list.iter().map(|d| d.key.0.as_str()).collect();
        println!("hotplug: {} devices {keys:?}", list.len());
    }))?;
    std::thread::sleep(Duration::from_secs(secs));
    Ok(())
}
