//! Any supported audio file (mp3, m4a/aac, ogg/vorbis, flac, wav at any rate) to a 16 kHz PCM16 WAV.

use crate::{Resampler, WavWriter};
use anyhow::{Context, bail};
use std::fs::File;
use std::path::Path;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, CODEC_TYPE_OPUS, DecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use vf_core::SAMPLE_RATE;

/// What `decode_to_wav` wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodedInfo {
    /// 1 or 2: stereo stays stereo, anything else becomes mono.
    pub channels: u16,
    pub duration_ms: u64,
    pub source_rate: u32,
}

/// File extensions `decode_to_wav` can read. Opus has no pure-Rust decoder in symphonia 0.5.
pub const SUPPORTED_EXTENSIONS: &[&str] = &["wav", "mp3", "m4a", "mp4", "aac", "ogg", "oga", "flac"];

/// Stereo whose side (L-R) energy is below this share of its mid (L+R) energy is dual mono: it becomes one channel,
/// so a stereo podcast or a mono source saved as stereo is not transcribed twice as Me and Them.
const DUAL_MONO_SIDE_RATIO: f64 = 0.1;

/// Decodes `src`, keeps distinct stereo or downmixes to mono, resamples to 16 kHz and writes PCM16 to `dest`.
/// On error `dest` is removed and the message names `src`.
pub fn decode_to_wav(src: &Path, dest: &Path) -> anyhow::Result<DecodedInfo> {
    let result = decode(src, dest);
    if result.is_err() {
        let _ = std::fs::remove_file(dest);
    }
    result.with_context(|| format!("decoding {}", src.display()))
}

fn decode(src: &Path, dest: &Path) -> anyhow::Result<DecodedInfo> {
    let file = File::open(src)?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = src.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let fmt_opts = FormatOptions { enable_gapless: true, ..Default::default() };
    let probed =
        symphonia::default::get_probe().format(&hint, mss, &fmt_opts, &MetadataOptions::default()).map_err(|e| {
            anyhow::anyhow!("unsupported or unreadable audio ({e}); supported: {}", SUPPORTED_EXTENSIONS.join(", "))
        })?;
    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .context("the file has no audio track")?;
    if track.codec_params.codec == CODEC_TYPE_OPUS {
        bail!("Opus audio is not supported yet; convert it first, e.g. `ffmpeg -i in.opus out.flac`");
    }
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| anyhow::anyhow!("unsupported codec: {e}"))?;

    let mut sink: Option<Sink> = None;
    let mut buf: Option<SampleBuffer<f32>> = None;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(SymError::ResetRequired) => break,
            Err(e) => return Err(e.into()),
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymError::DecodeError(e)) => {
                log::warn!("decode: skipping a bad packet in {}: {e}", src.display());
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        let spec = *decoded.spec();
        if sink.is_none() {
            sink = Some(Sink::new(dest, spec.rate, spec.channels.count() as u16)?);
        }
        let b = match buf.as_mut() {
            Some(b) if b.capacity() >= decoded.capacity() * spec.channels.count() => b,
            _ => buf.insert(SampleBuffer::new(decoded.capacity() as u64, spec)),
        };
        b.copy_interleaved_ref(decoded);
        sink.as_mut().expect("sink was just set").push(b.samples())?;
    }
    let sink = sink.context("the file contains no decodable audio")?;
    sink.finish()
}

/// Resamples each kept channel and writes interleaved frames, dropping the resampler's start latency.
struct Sink {
    dest: std::path::PathBuf,
    writer: WavWriter,
    mid_energy: f64,
    side_energy: f64,
    in_channels: usize,
    source_rate: u32,
    resamplers: Vec<Resampler>,
    pending: Vec<Vec<f32>>,
    skip: usize,
    in_frames: u64,
    written: u64,
    scratch: Vec<f32>,
}

impl Sink {
    fn new(dest: &Path, rate: u32, in_channels: u16) -> anyhow::Result<Sink> {
        let out_channels: u16 = if in_channels == 2 { 2 } else { 1 };
        let resamplers = if out_channels == 2 {
            vec![Resampler::new(rate, 1)?, Resampler::new(rate, 1)?]
        } else {
            vec![Resampler::new(rate, in_channels)?]
        };
        let skip = resamplers[0].output_delay();
        Ok(Sink {
            dest: dest.to_path_buf(),
            mid_energy: 0.0,
            side_energy: 0.0,
            writer: WavWriter::create(dest, out_channels, SAMPLE_RATE)?,
            in_channels: in_channels as usize,
            source_rate: rate,
            pending: vec![Vec::new(); resamplers.len()],
            resamplers,
            skip,
            in_frames: 0,
            written: 0,
            scratch: Vec::new(),
        })
    }

    fn expected_frames(&self) -> u64 {
        self.in_frames * u64::from(SAMPLE_RATE) / u64::from(self.source_rate)
    }

    fn push(&mut self, interleaved: &[f32]) -> anyhow::Result<()> {
        self.in_frames += (interleaved.len() / self.in_channels) as u64;
        self.feed(interleaved, None)
    }

    fn feed(&mut self, interleaved: &[f32], limit: Option<u64>) -> anyhow::Result<()> {
        if self.resamplers.len() == 2 {
            for (c, r) in self.resamplers.iter_mut().enumerate() {
                let ch: Vec<f32> = interleaved.iter().skip(c).step_by(2).copied().collect();
                self.pending[c].extend(r.process(&ch));
            }
        } else {
            let out = self.resamplers[0].process(interleaved);
            self.pending[0].extend(out);
        }
        let mut frames = self.pending.iter().map(Vec::len).min().unwrap_or(0);
        let skipped = self.skip.min(frames);
        if skipped > 0 {
            for p in &mut self.pending {
                p.drain(..skipped);
            }
            self.skip -= skipped;
            frames -= skipped;
        }
        let take = match limit {
            Some(l) => frames.min(l.saturating_sub(self.written) as usize),
            None => frames,
        };
        if take == 0 {
            return Ok(());
        }
        self.scratch.clear();
        if self.pending.len() == 2 {
            for (l, r) in self.pending[0][..take].iter().zip(&self.pending[1][..take]) {
                self.mid_energy += f64::from(l + r).powi(2);
                self.side_energy += f64::from(l - r).powi(2);
                self.scratch.extend([*l, *r]);
            }
        } else {
            self.scratch.extend_from_slice(&self.pending[0][..take]);
        }
        for p in &mut self.pending {
            p.drain(..take);
        }
        self.writer.write(&self.scratch)?;
        self.written += take as u64;
        Ok(())
    }

    /// Pushes silence through the resampler until every input frame has come out, then trims to length.
    fn finish(mut self) -> anyhow::Result<DecodedInfo> {
        let expected = self.expected_frames();
        let zeros = vec![0.0f32; 1024 * self.in_channels];
        let mut rounds = 0;
        while self.written < expected && rounds < 1_000 {
            self.feed(&zeros, Some(expected))?;
            rounds += 1;
        }
        anyhow::ensure!(expected > 0, "the file contains no audio samples");
        let mut channels = self.resamplers.len() as u16;
        let source_rate = self.source_rate;
        let frames = self.writer.finalize()?;
        if channels == 2 && self.side_energy <= DUAL_MONO_SIDE_RATIO * self.mid_energy {
            fold_to_mono(&self.dest)?;
            channels = 1;
        }
        Ok(DecodedInfo { channels, duration_ms: frames * 1000 / u64::from(SAMPLE_RATE), source_rate })
    }
}

/// Rewrites a 16 kHz stereo PCM16 file written by `WavWriter` as mono (L+R)/2, streaming.
fn fold_to_mono(path: &Path) -> anyhow::Result<()> {
    use std::io::{BufReader, Read};
    let tmp = path.with_extension("mono.tmp");
    let mut input = BufReader::new(File::open(path)?);
    let mut header = [0u8; 44];
    input.read_exact(&mut header)?;
    let mut writer = WavWriter::create(&tmp, 1, SAMPLE_RATE)?;
    let mut frame = [0u8; 4];
    let mut block = Vec::with_capacity(4096);
    loop {
        match input.read_exact(&mut frame) {
            Ok(()) => {
                let l = f32::from(i16::from_le_bytes([frame[0], frame[1]]));
                let r = f32::from(i16::from_le_bytes([frame[2], frame[3]]));
                block.push((l + r) / 2.0 / f32::from(i16::MAX));
                if block.len() == 4096 {
                    writer.write(&block)?;
                    block.clear();
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e.into()),
        }
    }
    writer.write(&block)?;
    writer.finalize()?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const FIXTURES: [&str; 3] = ["tone-44k-stereo.mp3", "tone-44k-stereo.ogg", "tone-44k-stereo.flac"];

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
    }

    fn read(path: &Path) -> (hound::WavSpec, Vec<f32>) {
        let mut r = hound::WavReader::open(path).unwrap();
        let spec = r.spec();
        let samples = r.samples::<i16>().map(|s| s.unwrap() as f32 / i16::MAX as f32).collect();
        (spec, samples)
    }

    fn zero_crossing_hz(samples: &[f32]) -> f32 {
        let crossings = samples.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        crossings as f32 * SAMPLE_RATE as f32 / samples.len() as f32
    }

    #[test]
    fn decodes_each_fixture_to_16k() {
        let dir = tempfile::tempdir().unwrap();
        for name in FIXTURES {
            let out = dir.path().join(format!("{name}.wav"));
            let info = decode_to_wav(&fixture(name), &out).unwrap_or_else(|e| panic!("{name}: {e:#}"));
            assert_eq!((info.channels, info.source_rate), (2, 44_100), "{name}");
            assert!(info.duration_ms.abs_diff(1000) <= 30, "{name}: {} ms", info.duration_ms);
            let (spec, samples) = read(&out);
            assert_eq!((spec.sample_rate, spec.channels, spec.bits_per_sample), (16_000, 2, 16), "{name}");
            let ms = samples.len() as u64 / 2 * 1000 / 16_000;
            assert!(ms.abs_diff(1000) <= 30, "{name}: {ms} ms on disk");
        }
    }

    #[test]
    fn keeps_channel_frequency() {
        let dir = tempfile::tempdir().unwrap();
        for name in FIXTURES {
            let out = dir.path().join(format!("{name}.wav"));
            decode_to_wav(&fixture(name), &out).unwrap();
            let (_, samples) = read(&out);
            let left: Vec<f32> = samples.iter().step_by(2).copied().collect();
            let right: Vec<f32> = samples.iter().skip(1).step_by(2).copied().collect();
            let trim = |v: &[f32]| v[1_600..v.len() - 1_600].to_vec();
            let (l, r) = (zero_crossing_hz(&trim(&left)), zero_crossing_hz(&trim(&right)));
            assert!((l - 440.0).abs() / 440.0 < 0.02, "{name}: left {l} Hz");
            assert!((r - 880.0).abs() / 880.0 < 0.02, "{name}: right {r} Hz");
        }
    }

    #[test]
    fn folds_dual_mono_stereo_to_one_channel() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("dual.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&src, spec).unwrap();
        for i in 0..44_100 {
            let v = ((i as f32 * 440.0 * std::f32::consts::TAU / 44_100.0).sin() * 8_000.0) as i16;
            w.write_sample(v).unwrap();
            w.write_sample(v).unwrap();
        }
        w.finalize().unwrap();
        let out = dir.path().join("out.wav");
        let info = decode_to_wav(&src, &out).unwrap();
        assert_eq!((info.channels, info.source_rate), (1, 44_100));
        assert!(info.duration_ms.abs_diff(1000) <= 30, "{} ms", info.duration_ms);
        let (spec, samples) = read(&out);
        assert_eq!((spec.channels, spec.sample_rate), (1, 16_000));
        let hz = zero_crossing_hz(&samples[1_600..samples.len() - 1_600]);
        assert!((hz - 440.0).abs() / 440.0 < 0.02, "{hz} Hz");
    }

    #[test]
    fn rejects_garbage() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("garbage.mp3");
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        let bytes: Vec<u8> = (0..4096)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x as u8
            })
            .collect();
        std::fs::write(&src, bytes).unwrap();
        let out = dir.path().join("out.wav");
        let err = format!("{:#}", decode_to_wav(&src, &out).unwrap_err());
        assert!(err.contains(&src.display().to_string()), "{err}");
        assert!(!out.exists());
    }

    #[test]
    fn downmixes_more_than_two_channels_and_passes_16k_through() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("six.wav");
        let spec = hound::WavSpec {
            channels: 6,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&src, spec).unwrap();
        for _ in 0..16_000 * 6 {
            w.write_sample(8_000i16).unwrap();
        }
        w.finalize().unwrap();
        let out = dir.path().join("out.wav");
        let info = decode_to_wav(&src, &out).unwrap();
        assert_eq!(info, DecodedInfo { channels: 1, duration_ms: 1000, source_rate: 16_000 });
        let (spec, samples) = read(&out);
        assert_eq!(spec.channels, 1);
        assert!((samples[8_000] - 8_000.0 / i16::MAX as f32).abs() < 0.001);
    }
}
