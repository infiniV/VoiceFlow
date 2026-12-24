//! One-shot playback of short embedded 16-bit mono WAVs on the default output device (the cue sounds).

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::time::Duration;
use vf_core::Result;

/// Decodes a 16-bit PCM mono WAV to samples in [-1, 1] and its rate.
pub fn decode_wav(bytes: &[u8]) -> Result<(Vec<f32>, u32)> {
    let r = hound::WavReader::new(std::io::Cursor::new(bytes))?;
    let spec = r.spec();
    anyhow::ensure!(
        spec.channels == 1 && spec.bits_per_sample == 16 && spec.sample_format == hound::SampleFormat::Int,
        "cue must be 16-bit mono PCM, got {spec:?}"
    );
    let samples =
        r.into_samples::<i16>().map(|s| s.map(|v| f32::from(v) / 32768.0)).collect::<std::result::Result<_, _>>()?;
    Ok((samples, spec.sample_rate))
}

/// Plays `wav` on a background thread and returns at once; failures are logged, never raised.
pub fn play_wav(wav: &'static [u8]) {
    std::thread::spawn(move || {
        if let Err(e) = play_blocking(wav) {
            log::warn!("cue playback: {e:#}");
        }
    });
}

fn play_blocking(wav: &[u8]) -> Result<()> {
    let (samples, rate) = decode_wav(wav)?;
    let device = cpal::default_host().default_output_device().ok_or_else(|| anyhow::anyhow!("no output device"))?;
    let config = device.default_output_config()?;
    let out_rate = config.sample_rate();
    let channels = usize::from(config.channels());
    let pcm = resample_linear(&samples, rate, out_rate);
    let secs = pcm.len() as f64 / f64::from(out_rate);
    use cpal::SampleFormat as F;
    let stream = match config.sample_format() {
        F::F32 => build::<f32>(&device, &config, pcm, channels),
        F::I16 => build::<i16>(&device, &config, pcm, channels),
        F::I32 => build::<i32>(&device, &config, pcm, channels),
        F::U16 => build::<u16>(&device, &config, pcm, channels),
        F::U8 => build::<u8>(&device, &config, pcm, channels),
        other => anyhow::bail!("unsupported output format {other:?}"),
    }?;
    stream.play()?;
    std::thread::sleep(Duration::from_secs_f64(secs) + Duration::from_millis(150));
    Ok(())
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    pcm: Vec<f32>,
    channels: usize,
) -> Result<cpal::Stream>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let mut pos = 0;
    let stream = device.build_output_stream::<T, _, _>(
        config.config(),
        move |out: &mut [T], _| {
            for frame in out.chunks_mut(channels) {
                let v = pcm.get(pos).copied().unwrap_or(0.0);
                pos += 1;
                frame.fill(T::from_sample_(v));
            }
        },
        |e| log::warn!("cue stream: {e}"),
        Some(Duration::from_secs(2)),
    )?;
    Ok(stream)
}

fn resample_linear(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    let step = f64::from(from) / f64::from(to);
    let n = (input.len() as f64 / step) as usize;
    (0..n)
        .map(|i| {
            let x = i as f64 * step;
            let j = x as usize;
            let t = (x - j as f64) as f32;
            let a = input[j];
            let b = input.get(j + 1).copied().unwrap_or(a);
            a + (b - a) * t
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_keeps_duration_and_endpoints() {
        let x: Vec<f32> = (0..22050).map(|i| i as f32 / 22050.0).collect();
        let y = resample_linear(&x, 22050, 48000);
        assert_eq!(y.len(), 48000);
        assert_eq!(y[0], 0.0);
        assert!((y[47999] - x[22049]).abs() < 1e-3);
    }
}
