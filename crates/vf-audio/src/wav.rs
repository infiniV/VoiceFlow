use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;
use vf_core::Result;

const HEADER_EVERY_SECS: u64 = 2;

/// PCM16 WAV whose header is rewritten every 2 s, so a crash leaves a playable file (R37).
pub struct WavWriter {
    out: Option<BufWriter<File>>,
    channels: u16,
    sample_rate: u32,
    samples: u64,
    header_at_frames: u64,
}

impl WavWriter {
    pub fn create(path: &Path, channels: u16, sample_rate: u32) -> Result<WavWriter> {
        anyhow::ensure!(matches!(channels, 1 | 2), "WavWriter supports 1 or 2 channels, got {channels}");
        anyhow::ensure!(sample_rate > 0, "sample rate must be positive");
        let mut out = BufWriter::new(File::create(path)?);
        out.write_all(&header(channels, sample_rate, 0))?;
        out.flush()?;
        Ok(WavWriter { out: Some(out), channels, sample_rate, samples: 0, header_at_frames: 0 })
    }

    /// Samples are interleaved when `channels` is 2.
    pub fn write(&mut self, samples: &[f32]) -> Result<()> {
        let out = self.out.as_mut().ok_or_else(|| anyhow::anyhow!("WavWriter already finalized"))?;
        for &s in samples {
            let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
            out.write_all(&v.to_le_bytes())?;
        }
        self.samples += samples.len() as u64;
        if self.frames() - self.header_at_frames >= HEADER_EVERY_SECS * u64::from(self.sample_rate) {
            self.rewrite_header()?;
        }
        Ok(())
    }

    /// Hands everything written so far to the system, so killing the process loses none of it.
    pub fn flush(&mut self) -> Result<()> {
        if let Some(out) = self.out.as_mut() {
            out.flush()?;
        }
        Ok(())
    }

    /// Returns the number of frames written.
    pub fn finalize(mut self) -> Result<u64> {
        self.rewrite_header()?;
        self.out = None;
        Ok(self.frames())
    }

    fn frames(&self) -> u64 {
        self.samples / u64::from(self.channels)
    }

    fn rewrite_header(&mut self) -> Result<()> {
        let frames = self.frames();
        let data_bytes = u32::try_from(frames * u64::from(self.channels) * 2)
            .map_err(|_| anyhow::anyhow!("WAV data exceeds 4 GiB"))?;
        let Some(out) = self.out.as_mut() else { return Ok(()) };
        out.flush()?;
        let file = out.get_mut();
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&header(self.channels, self.sample_rate, data_bytes))?;
        file.seek(SeekFrom::End(0))?;
        file.sync_data()?;
        self.header_at_frames = frames;
        Ok(())
    }
}

/// Makes the header of a mono 16-bit file match its length after a crash. Returns the number of samples.
pub fn repair_mono(path: &Path, sample_rate: u32) -> Result<u64> {
    let mut file = File::options().write(true).open(path)?;
    let samples = file.metadata()?.len().saturating_sub(44) / 2;
    file.write_all(&header(1, sample_rate, u32::try_from(samples * 2)?))?;
    file.sync_data()?;
    Ok(samples)
}

impl Drop for WavWriter {
    fn drop(&mut self) {
        if self.out.is_some()
            && let Err(e) = self.rewrite_header()
        {
            log::warn!("wav: header rewrite on drop failed: {e}");
        }
    }
}

fn header(channels: u16, sample_rate: u32, data_bytes: u32) -> [u8; 44] {
    let block_align = channels * 2;
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(36 + data_bytes).to_le_bytes());
    h[8..16].copy_from_slice(b"WAVEfmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes());
    h[22..24].copy_from_slice(&channels.to_le_bytes());
    h[24..28].copy_from_slice(&sample_rate.to_le_bytes());
    h[28..32].copy_from_slice(&(sample_rate * u32::from(block_align)).to_le_bytes());
    h[32..34].copy_from_slice(&block_align.to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data_bytes.to_le_bytes());
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use std::time::{Duration, Instant};

    const CHILD_ENV: &str = "VF_AUDIO_WAV_CHILD";

    fn tone(n: usize, offset: usize) -> Vec<f32> {
        (offset..offset + n).map(|i| ((i as f32) * 0.05).sin() * 0.5).collect()
    }

    #[test]
    fn wav_writer_round_trips_mono_and_stereo() {
        let dir = tempfile::tempdir().unwrap();
        for channels in [1u16, 2] {
            let path = dir.path().join(format!("t{channels}.wav"));
            let mut w = WavWriter::create(&path, channels, 16_000).unwrap();
            let data = tone(16_000 * channels as usize * 5, 0);
            for block in data.chunks(1_600) {
                w.write(block).unwrap();
            }
            assert_eq!(w.finalize().unwrap(), 80_000);
            let mut r = hound::WavReader::open(&path).unwrap();
            let spec = r.spec();
            assert_eq!((spec.channels, spec.sample_rate, spec.bits_per_sample), (channels, 16_000, 16));
            assert_eq!(r.duration(), 80_000);
            let first: Vec<i16> = r.samples::<i16>().take(4).map(|s| s.unwrap()).collect();
            let want: Vec<i16> = data[..4].iter().map(|s| (s * i16::MAX as f32).round() as i16).collect();
            assert_eq!(first, want);
        }
    }

    #[test]
    fn wav_child_writer() {
        let Ok(path) = std::env::var(CHILD_ENV) else { return };
        let path = Path::new(&path);
        let mut w = WavWriter::create(path, 2, 16_000).unwrap();
        let mut written = 0;
        while written < 16_000 * 2 * 5 / 2 {
            w.write(&tone(3_200, written)).unwrap();
            written += 3_200;
        }
        std::fs::write(path.with_extension("ready"), b"").unwrap();
        loop {
            w.write(&tone(3_200, written)).unwrap();
            written += 3_200;
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn wav_writer_crash_leaves_playable_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crash.wav");
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "wav::tests::wav_child_writer", "--nocapture", "--test-threads=1"])
            .env(CHILD_ENV, &path)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        while !path.with_extension("ready").exists() {
            assert!(Instant::now() < deadline, "child never got ready");
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(300));
        child.kill().unwrap();
        child.wait().unwrap();
        let mut r = hound::WavReader::open(&path).expect("killed file must parse");
        assert_eq!(r.spec().channels, 2);
        let frames = r.duration();
        assert!(frames >= 32_000, "only {frames} frames survived");
        let samples: Vec<i16> = r.samples::<i16>().map(|s| s.unwrap()).collect();
        assert_eq!(samples.len() as u32, frames * 2);
        let file_len = std::fs::metadata(&path).unwrap().len();
        assert!(file_len >= 44 + u64::from(frames) * 4);
    }

    #[test]
    fn repair_keeps_every_flushed_sample() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cut.wav");
        let mut w = WavWriter::create(&path, 1, 16_000).unwrap();
        w.write(&tone(24_000, 0)).unwrap();
        w.flush().unwrap();
        std::mem::forget(w); // a killed process runs no Drop
        assert_eq!(hound::WavReader::open(&path).unwrap().duration(), 0);
        assert_eq!(repair_mono(&path, 16_000).unwrap(), 24_000);
        assert_eq!(hound::WavReader::open(&path).unwrap().duration(), 24_000);
        std::fs::write(&path, b"").unwrap();
        assert_eq!(repair_mono(&path, 16_000).unwrap(), 0);
    }

    #[test]
    fn wav_writer_rejects_more_than_two_channels() {
        let dir = tempfile::tempdir().unwrap();
        assert!(WavWriter::create(&dir.path().join("x.wav"), 3, 16_000).is_err());
    }
}
