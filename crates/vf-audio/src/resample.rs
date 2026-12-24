use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler as _};
use vf_core::{Result, SAMPLE_RATE};

/// Converts interleaved input at any rate and channel count to 16 kHz mono f32.
pub struct Resampler {
    channels: usize,
    fft: Option<Fft<f32>>,
    pending: Vec<f32>,
    out: Vec<f32>,
}

impl Resampler {
    pub fn new(in_rate: u32, in_channels: u16) -> Result<Resampler> {
        anyhow::ensure!(in_rate > 0 && in_channels > 0, "invalid input format {in_rate} Hz x {in_channels}");
        let fft = if in_rate == SAMPLE_RATE {
            None
        } else {
            let chunk = (in_rate as usize / 100).max(64);
            Some(Fft::<f32>::new(in_rate as usize, SAMPLE_RATE as usize, chunk, 1, FixedSync::Input)?)
        };
        let out = vec![0.0; fft.as_ref().map_or(0, |f| f.output_frames_max())];
        Ok(Resampler { channels: in_channels as usize, fft, pending: Vec::new(), out })
    }

    /// Output frames of latency the resampler adds at the start (0 at 16 kHz).
    pub fn output_delay(&self) -> usize {
        self.fft.as_ref().map_or(0, |f| f.output_delay())
    }

    pub fn process(&mut self, interleaved: &[f32]) -> Vec<f32> {
        let mono =
            interleaved.chunks_exact(self.channels).map(|frame| frame.iter().sum::<f32>() / self.channels as f32);
        let Some(fft) = self.fft.as_mut() else {
            return mono.collect();
        };
        self.pending.extend(mono);
        let mut result = Vec::new();
        let mut used = 0;
        loop {
            let need = fft.input_frames_next();
            if self.pending.len() - used < need {
                break;
            }
            let input = &self.pending[used..used + need];
            let Ok(adapter_in) = InterleavedSlice::new(input, 1, need) else { break };
            let frames = self.out.len();
            let Ok(mut adapter_out) = InterleavedSlice::new_mut(&mut self.out, 1, frames) else { break };
            match fft.process_into_buffer(&adapter_in, &mut adapter_out, None) {
                Ok((consumed, produced)) => {
                    used += consumed;
                    result.extend_from_slice(&self.out[..produced]);
                }
                Err(e) => {
                    log::warn!("resampler: {e}");
                    break;
                }
            }
        }
        self.pending.drain(..used);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zero_crossing_hz(samples: &[f32], rate: f32) -> f32 {
        let crossings = samples.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        crossings as f32 * rate / samples.len() as f32
    }

    fn stereo_sine(freq: f32, rate: u32, secs: f32) -> Vec<f32> {
        let n = (rate as f32 * secs) as usize;
        (0..n)
            .flat_map(|i| {
                let v = (2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin() * 0.5;
                [v, v]
            })
            .collect()
    }

    #[test]
    fn resampler_48k_stereo_sine_keeps_frequency() {
        let mut r = Resampler::new(48_000, 2).unwrap();
        let input = stereo_sine(440.0, 48_000, 2.0);
        let mut out = Vec::new();
        for block in input.chunks(1024 * 2) {
            out.extend(r.process(block));
        }
        let expected = 2.0 * 16_000.0;
        assert!((out.len() as f32 - expected).abs() < 1_000.0, "got {} samples", out.len());
        let steady = &out[2_000..out.len() - 500];
        let hz = zero_crossing_hz(steady, 16_000.0);
        assert!((hz - 440.0).abs() / 440.0 < 0.01, "measured {hz} Hz");
        let peak = steady.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        assert!((peak - 0.5).abs() < 0.05, "peak {peak}");
    }

    #[test]
    fn resampler_16k_mono_passes_through() {
        let mut r = Resampler::new(16_000, 1).unwrap();
        assert_eq!(r.process(&[0.1, 0.2, 0.3]), vec![0.1, 0.2, 0.3]);
    }

    #[test]
    fn resampler_downmixes_44k_six_channels() {
        let mut r = Resampler::new(44_100, 6).unwrap();
        let input: Vec<f32> = (0..44_100).flat_map(|_| [0.3f32; 6]).collect();
        let out = r.process(&input);
        assert!(out.len() > 15_000, "got {}", out.len());
        assert!((out[out.len() / 2] - 0.3).abs() < 0.01);
    }
}
