//! `cargo run -p vf-audio --example loopback -- <secs> [out.wav] [reference.wav]`: records system audio
//! from the default output and, given a reference, prints the best normalized cross-correlation.
#![allow(clippy::print_stdout, clippy::print_stderr, reason = "command-line example: output is the point")]

use std::time::{Duration, Instant};
use vf_audio::{LoopbackSource, Resampler, WavWriter};
use vf_core::{CaptureSource, SAMPLE_RATE};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let secs: f32 = args.next().as_deref().unwrap_or("3").parse()?;
    let out = args.next().map(Into::into).unwrap_or_else(|| std::env::temp_dir().join("vf-audio-loopback.wav"));
    let reference = args.next();
    let mut src = LoopbackSource::open(None)?;
    println!("device: {} ({:?})", src.info().name, src.info().key);
    let (tx, mut rx) = tokio::sync::mpsc::channel(256);
    let want = (secs * SAMPLE_RATE as f32) as usize;
    src.start(tx)?;
    let deadline = Instant::now() + Duration::from_secs_f32(secs * 2.0 + 2.0);
    let mut samples = Vec::with_capacity(want);
    while samples.len() < want && Instant::now() < deadline {
        match rx.try_recv() {
            Ok(chunk) => samples.extend(chunk.samples),
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    src.stop()?;
    samples.truncate(want);
    let mut wav = WavWriter::create(&out, 1, SAMPLE_RATE)?;
    wav.write(&samples)?;
    let frames = wav.finalize()?;
    let rms = (samples.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / samples.len().max(1) as f64).sqrt();
    println!("wrote {} frames={frames} rms={rms:.6}", out.display());
    if let Some(reference) = reference {
        let (corr, lag) = best_correlation(&samples, &read_16k_mono(&reference)?);
        println!("correlation={corr:.4} lag_ms={:.1}", lag as f64 * 1000.0 / f64::from(SAMPLE_RATE));
    }
    Ok(())
}

fn read_16k_mono(path: &str) -> anyhow::Result<Vec<f32>> {
    let mut r = hound::WavReader::open(path)?;
    let spec = r.spec();
    let raw: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let scale = (1i64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>().map(|s| s.map(|v| v as f32 / scale)).collect::<Result<_, _>>()?
        }
    };
    Ok(Resampler::new(spec.sample_rate, spec.channels)?.process(&raw))
}

/// Max over lags of |sum x[i] y[i - lag]| / sqrt(sum x^2 sum y^2) on the overlap (>= 1 s),
/// searched at 4 kHz then refined at 16 kHz. Returns (correlation, lag in samples of x after y).
fn best_correlation(x: &[f32], y: &[f32]) -> (f64, i64) {
    let decimate = |v: &[f32]| -> Vec<f32> { v.chunks(4).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect() };
    let (xd, yd) = (decimate(x), decimate(y));
    let (coarse, _) = search(&xd, &yd, -(yd.len() as i64)..xd.len() as i64, SAMPLE_RATE as usize / 4);
    search(x, y, coarse * 4 - 8..coarse * 4 + 9, SAMPLE_RATE as usize).1.unwrap_or((0.0, coarse * 4))
}

fn search(x: &[f32], y: &[f32], lags: std::ops::Range<i64>, min_overlap: usize) -> (i64, Option<(f64, i64)>) {
    let mut best: Option<(f64, i64)> = None;
    for lag in lags {
        let start = lag.max(0) as usize;
        let end = (x.len() as i64).min(y.len() as i64 + lag).max(0) as usize;
        if end <= start || end - start < min_overlap {
            continue;
        }
        let (mut xy, mut xx, mut yy) = (0f64, 0f64, 0f64);
        for i in start..end {
            let (a, b) = (f64::from(x[i]), f64::from(y[(i as i64 - lag) as usize]));
            xy += a * b;
            xx += a * a;
            yy += b * b;
        }
        if xx > 0.0 && yy > 0.0 {
            let c = xy.abs() / (xx * yy).sqrt();
            if best.is_none_or(|(b, _)| c > b) {
                best = Some((c, lag));
            }
        }
    }
    (best.map_or(0, |(_, l)| l), best)
}
