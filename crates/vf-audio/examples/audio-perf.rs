//! `cargo run -p vf-audio --example audio-perf -- [cycles] [idle_secs] [device-key]`: start-to-first-chunk latency over
//! start/stop cycles on one open mic, then process CPU while the mic stays open and idle.
#![allow(clippy::print_stdout, clippy::print_stderr, reason = "command-line example: output is the point")]

use std::time::{Duration, Instant};
use vf_audio::MicSource;
use vf_core::{CaptureSource, DeviceKey};

fn cpu_ticks(pid: &str) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    Some(fields.get(11)?.parse::<u64>().ok()? + fields.get(12)?.parse::<u64>().ok()?)
}

fn pid_of(comm: &str) -> Option<String> {
    std::fs::read_dir("/proc").ok()?.flatten().find_map(|e| {
        let name = e.file_name().into_string().ok()?;
        let c = std::fs::read_to_string(e.path().join("comm")).ok()?;
        (c.trim() == comm && name.chars().all(|ch| ch.is_ascii_digit())).then_some(name)
    })
}

fn stats(v: &mut [f64]) -> String {
    v.sort_by(f64::total_cmp);
    let pct = |p: f64| v[((v.len() - 1) as f64 * p).round() as usize];
    format!("n={} min={:.3} p50={:.3} p95={:.3} max={:.3}", v.len(), v[0], pct(0.5), pct(0.95), v[v.len() - 1])
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let cycles: usize = args.next().as_deref().unwrap_or("20").parse()?;
    let idle_secs: u64 = args.next().as_deref().unwrap_or("60").parse()?;
    let key = args.next().map(DeviceKey);
    let t_open = Instant::now();
    let mut mic = MicSource::open(key.as_ref())?;
    println!("device={} open_ms={:.1}", mic.info().name, t_open.elapsed().as_secs_f64() * 1000.0);
    std::thread::sleep(Duration::from_millis(800));
    let (mut first, mut live, mut preroll) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..cycles {
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        let t = Instant::now();
        mic.start(tx)?;
        let c0 = rx.blocking_recv().expect("first chunk");
        first.push(t.elapsed().as_secs_f64() * 1000.0);
        preroll.push(c0.samples.len() as f64 / 16.0);
        let c1 = rx.blocking_recv().expect("live chunk");
        live.push(t.elapsed().as_secs_f64() * 1000.0);
        assert!(c1.at_ms >= c0.at_ms);
        mic.stop()?;
        std::thread::sleep(Duration::from_millis(600));
    }
    println!("start_to_first_chunk_ms {}", stats(&mut first));
    println!("start_to_first_live_chunk_ms {}", stats(&mut live));
    println!("first_chunk_audio_ms {}", stats(&mut preroll));
    let tick_hz = 100.0;
    let me = std::process::id().to_string();
    let pw = pid_of("pipewire");
    let (a0, p0, t0) = (cpu_ticks(&me), pw.as_deref().and_then(cpu_ticks), Instant::now());
    std::thread::sleep(Duration::from_secs(idle_secs));
    let wall = t0.elapsed().as_secs_f64();
    let pct = |a: Option<u64>, b: Option<u64>| match (a, b) {
        (Some(a), Some(b)) => format!("{:.3}", (b - a) as f64 / tick_hz / wall * 100.0),
        _ => "n/a".into(),
    };
    println!(
        "idle_open_cpu_pct_of_one_core={} over {wall:.1}s (pipewire daemon, whole graph: {})",
        pct(a0, cpu_ticks(&me)),
        pct(p0, pw.as_deref().and_then(cpu_ticks))
    );
    drop(mic);
    Ok(())
}
