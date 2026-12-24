//! `cargo run -p vf-audio --example record -- <secs> [out.wav] [device-key]`: records a mic (default input when no key).
#![allow(clippy::print_stdout, clippy::print_stderr, reason = "command-line example: output is the point")]

use std::time::Instant;
use vf_audio::{MicSource, WavWriter};
use vf_core::{CaptureSource, DeviceKey, SAMPLE_RATE};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let secs: f32 = args.next().as_deref().unwrap_or("3").parse()?;
    let out = args.next().map(Into::into).unwrap_or_else(|| std::env::temp_dir().join("vf-audio-record.wav"));
    let key = args.next().map(DeviceKey);
    let t_open = Instant::now();
    let mut mic = MicSource::open(key.as_ref())?;
    println!("device: {} ({:?}) open_ms={}", mic.info().name, mic.info().key, t_open.elapsed().as_millis());
    let (tx, mut rx) = tokio::sync::mpsc::channel(256);
    let want = (secs * SAMPLE_RATE as f32) as usize;
    let t_start = Instant::now();
    mic.start(tx)?;
    let mut samples = Vec::with_capacity(want);
    let mut first_ms = None;
    while samples.len() < want {
        let Some(chunk) = rx.blocking_recv() else { break };
        first_ms.get_or_insert(t_start.elapsed().as_secs_f64() * 1000.0);
        samples.extend(chunk.samples);
    }
    mic.stop()?;
    samples.truncate(want);
    let mut wav = WavWriter::create(&out, 1, SAMPLE_RATE)?;
    wav.write(&samples)?;
    let frames = wav.finalize()?;
    let rms = (samples.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / samples.len().max(1) as f64).sqrt();
    let peak = samples.iter().fold(0f32, |a, s| a.max(s.abs()));
    println!(
        "wrote {} frames={frames} secs={:.3} rms={rms:.6} peak={peak:.4} first_chunk_ms={:.2}",
        out.display(),
        frames as f64 / f64::from(SAMPLE_RATE),
        first_ms.unwrap_or(f64::NAN)
    );
    Ok(())
}
