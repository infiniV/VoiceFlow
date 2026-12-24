//! One-shot playback of short embedded 16-bit WAVs, mono or stereo, on the default output device (the cue sounds).

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::time::Duration;
use vf_core::Result;

/// Left and right. A mono sound has the same in both.
type Frame = [f32; 2];

/// Decodes a 16-bit PCM WAV with one or two channels to frames in [-1, 1] and its rate.
pub fn decode_wav(bytes: &[u8]) -> Result<(Vec<Frame>, u32)> {
    let r = hound::WavReader::new(std::io::Cursor::new(bytes))?;
    let spec = r.spec();
    anyhow::ensure!(
        matches!(spec.channels, 1 | 2) && spec.bits_per_sample == 16 && spec.sample_format == hound::SampleFormat::Int,
        "a cue must be 16-bit PCM with one or two channels, got {spec:?}"
    );
    let samples: Vec<f32> =
        r.into_samples::<i16>().map(|s| s.map(|v| f32::from(v) / 32768.0)).collect::<std::result::Result<_, _>>()?;
    let frames = samples.chunks_exact(usize::from(spec.channels)).map(|f| [f[0], f[f.len() - 1]]).collect();
    Ok((frames, spec.sample_rate))
}

/// Puts one frame on a device with any number of channels: one speaker gets the average, and on more than two only the
/// front pair plays (every platform lists left and right first).
fn place(frame: Frame, out: &mut [f32]) {
    match out {
        [] => {}
        [one] => *one = (frame[0] + frame[1]) / 2.0,
        [left, right, rest @ ..] => {
            [*left, *right] = frame;
            rest.fill(0.0);
        }
    }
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
    let (frames, rate) = decode_wav(wav)?;
    let device = cpal::default_host().default_output_device().ok_or_else(|| anyhow::anyhow!("no output device"))?;
    let config = device.default_output_config()?;
    let out_rate = config.sample_rate();
    let channels = usize::from(config.channels());
    let pcm = resample_linear(&frames, rate, out_rate);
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
    pcm: Vec<Frame>,
    channels: usize,
) -> Result<cpal::Stream>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let mut pos = 0;
    let mut placed = vec![0.0; channels];
    let stream = device.build_output_stream::<T, _, _>(
        config.config(),
        move |out: &mut [T], _| {
            for frame in out.chunks_mut(channels) {
                place(pcm.get(pos).copied().unwrap_or_default(), &mut placed);
                pos += 1;
                for (out, v) in frame.iter_mut().zip(&placed) {
                    *out = T::from_sample_(*v);
                }
            }
        },
        |e| log::warn!("cue stream: {e}"),
        Some(Duration::from_secs(2)),
    )?;
    Ok(stream)
}

fn resample_linear(input: &[Frame], from: u32, to: u32) -> Vec<Frame> {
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
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(channels: u16, samples: &[i16]) -> Vec<u8> {
        let spec = hound::WavSpec {
            channels,
            sample_rate: 22_050,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut file = std::io::Cursor::new(Vec::new());
        let mut w = hound::WavWriter::new(&mut file, spec).unwrap();
        samples.iter().for_each(|s| w.write_sample(*s).unwrap());
        w.finalize().unwrap();
        file.into_inner()
    }

    #[test]
    fn a_mono_and_a_stereo_sound_reach_the_right_ears() {
        let (mono, rate) = decode_wav(&wav(1, &[16_384, -16_384])).unwrap();
        assert_eq!((mono, rate), (vec![[0.5, 0.5], [-0.5, -0.5]], 22_050));
        let (stereo, _) = decode_wav(&wav(2, &[16_384, 0, 0, -16_384])).unwrap();
        assert_eq!(stereo, [[0.5, 0.0], [0.0, -0.5]]);
        assert!(decode_wav(&wav(3, &[0, 0, 0])).is_err());
    }

    #[test]
    fn every_number_of_speakers_gets_the_sound_once() {
        let on = |channels: usize| {
            let mut out = vec![9.0; channels];
            place([0.5, -0.25], &mut out);
            out
        };
        assert_eq!(on(1), [0.125]);
        assert_eq!(on(2), [0.5, -0.25]);
        assert_eq!(on(6), [0.5, -0.25, 0.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn resample_keeps_duration_endpoints_and_sides() {
        let x: Vec<Frame> = (0..22050).map(|i| i as f32 / 22050.0).map(|v| [v, -v]).collect();
        let y = resample_linear(&x, 22050, 48000);
        assert_eq!(y.len(), 48000);
        assert_eq!(y[0], [0.0, 0.0]);
        assert!((y[47999][0] - x[22049][0]).abs() < 1e-3);
        assert!(y.iter().all(|[l, r]| *l == -*r));
    }
}
