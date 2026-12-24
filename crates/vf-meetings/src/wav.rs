use anyhow::{Context, bail};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use vf_core::{Result, SAMPLE_RATE};

const HEADER_BYTES: u64 = 44;

/// PCM16 16 kHz WAV writer. Every write reaches the file and the header sizes are rewritten each second of audio,
/// so a crash leaves a playable file that `repair` can complete.
pub(crate) struct WavWriter {
    file: File,
    channels: u16,
    data_bytes: u64,
    since_refresh: u64,
    bytes: Vec<u8>,
}

impl WavWriter {
    const REFRESH_BYTES: u64 = SAMPLE_RATE as u64 * 2;

    pub(crate) fn create(path: &Path, channels: u16) -> Result<WavWriter> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)
            .with_context(|| format!("creating {}", path.display()))?;
        if let Err(e) = file.write_all(&header(channels, 0)) {
            let _ = std::fs::remove_file(path);
            return Err(e.into());
        }
        Ok(WavWriter { file, channels, data_bytes: 0, since_refresh: 0, bytes: Vec::new() })
    }

    /// Writes `n` interleaved frames: channel `c` takes `lanes[c]`, then silence past its end.
    pub(crate) fn write_frames(&mut self, lanes: &[&[f32]], n: usize) -> io::Result<()> {
        let width = lanes.len();
        self.bytes.clear();
        self.bytes.resize(n * width * 2, 0);
        let out: &mut [u8] = &mut self.bytes;
        for (c, lane) in lanes.iter().enumerate() {
            let lane: &[f32] = &lane[..lane.len().min(n)];
            let mut i = 0;
            while i < lane.len() {
                let v = (lane[i] * i16::MAX as f32) as i16;
                let o = (i * width + c) * 2;
                out[o] = v as u8;
                out[o + 1] = (v >> 8) as u8;
                i += 1;
            }
        }
        self.file.write_all(&self.bytes)?;
        self.data_bytes += self.bytes.len() as u64;
        self.since_refresh += self.bytes.len() as u64;
        if self.since_refresh >= Self::REFRESH_BYTES * self.channels as u64 {
            self.refresh_header()?;
        }
        Ok(())
    }

    pub(crate) fn frames(&self) -> u64 {
        self.data_bytes / (2 * self.channels as u64)
    }

    fn refresh_header(&mut self) -> io::Result<()> {
        self.since_refresh = 0;
        write_sizes(&mut self.file, self.data_bytes)?;
        self.file.seek(SeekFrom::End(0))?;
        Ok(())
    }

    pub(crate) fn finish(&mut self) -> io::Result<u64> {
        self.refresh_header()?;
        self.file.sync_all()?;
        Ok(self.frames())
    }

    /// After a write has failed: makes a whole file at `path` of what reached the disk, and returns its frames. Bytes
    /// that are already on a full disk can be rewritten, and a deleted file lives until its handle closes.
    pub(crate) fn salvage(mut self, path: &Path) -> io::Result<u64> {
        let block = 2 * self.channels as u64;
        let written = self.file.metadata()?.len().saturating_sub(HEADER_BYTES);
        self.data_bytes = written - written % block;
        self.file.set_len(HEADER_BYTES + self.data_bytes)?;
        self.refresh_header()?;
        if !path.exists() {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            self.file.rewind()?;
            let mut copy = File::create(path)?;
            io::copy(&mut self.file, &mut copy)?;
            self.file = copy;
        }
        self.file.sync_all()?;
        Ok(self.frames())
    }
}

fn header(channels: u16, data_bytes: u64) -> [u8; HEADER_BYTES as usize] {
    let block_align = channels * 2;
    let byte_rate = SAMPLE_RATE * block_align as u32;
    let data = data_bytes.min(u32::MAX as u64 - 36) as u32;
    let mut h = [0u8; HEADER_BYTES as usize];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(36 + data).to_le_bytes());
    h[8..16].copy_from_slice(b"WAVEfmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes());
    h[22..24].copy_from_slice(&channels.to_le_bytes());
    h[24..28].copy_from_slice(&SAMPLE_RATE.to_le_bytes());
    h[28..32].copy_from_slice(&byte_rate.to_le_bytes());
    h[32..34].copy_from_slice(&block_align.to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data.to_le_bytes());
    h
}

fn write_sizes(file: &mut File, data_bytes: u64) -> io::Result<()> {
    let data = data_bytes.min(u32::MAX as u64 - 36) as u32;
    file.seek(SeekFrom::Start(4))?;
    file.write_all(&(36 + data).to_le_bytes())?;
    file.seek(SeekFrom::Start(40))?;
    file.write_all(&data.to_le_bytes())?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WavInfo {
    pub channels: u16,
    pub sample_rate: u32,
    pub bits: u16,
    /// Byte offset of the first sample.
    pub data_offset: u64,
    /// Data bytes as the header declares them (stale after a crash).
    pub declared_bytes: u64,
    pub file_bytes: u64,
}

impl WavInfo {
    pub fn block_align(&self) -> u64 {
        self.channels as u64 * (self.bits as u64 / 8)
    }
    /// Whole frames actually present on disk.
    pub fn frames_on_disk(&self) -> u64 {
        let avail = self.file_bytes.saturating_sub(self.data_offset);
        let bytes = if self.declared_bytes > 0 && self.declared_bytes <= avail { self.declared_bytes } else { avail };
        bytes / self.block_align().max(1)
    }
}

/// Parses a RIFF/WAVE header, tolerating stale sizes and extra chunks before `data`.
pub fn read_wav_info(path: &Path) -> Result<WavInfo> {
    let mut f = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let file_bytes = f.metadata()?.len();
    let mut head = vec![0u8; 4096.min(file_bytes as usize)];
    f.read_exact(&mut head)?;
    if head.len() < 12 || &head[0..4] != b"RIFF" || &head[8..12] != b"WAVE" {
        bail!("{} is not a WAV file", path.display());
    }
    let mut pos = 12usize;
    let mut fmt = None;
    while pos + 8 <= head.len() {
        let id = &head[pos..pos + 4];
        let size = u32::from_le_bytes(head[pos + 4..pos + 8].try_into()?) as usize;
        let body = pos + 8;
        if id == b"fmt " && body + 16 <= head.len() {
            let u16_at = |o: usize| u16::from_le_bytes([head[body + o], head[body + o + 1]]);
            let rate = u32::from_le_bytes(head[body + 4..body + 8].try_into()?);
            fmt = Some((u16_at(2), rate, u16_at(14)));
        } else if id == b"data" {
            let (channels, sample_rate, bits) = fmt.context("WAV data chunk before fmt chunk")?;
            if channels == 0 || bits != 16 {
                bail!("unsupported WAV layout: {channels} channels, {bits} bits");
            }
            return Ok(WavInfo {
                channels,
                sample_rate,
                bits,
                data_offset: body as u64,
                declared_bytes: size as u64,
                file_bytes,
            });
        }
        pos = body + size + (size & 1);
    }
    bail!("{} has no data chunk", path.display())
}

/// Drops a trailing partial frame and rewrites the header sizes to match the file. Returns the repaired info.
pub(crate) fn repair(path: &Path) -> Result<WavInfo> {
    let info = read_wav_info(path)?;
    let avail = info.file_bytes.saturating_sub(info.data_offset);
    let data_bytes = avail - avail % info.block_align();
    let mut f = OpenOptions::new().write(true).open(path)?;
    f.set_len(info.data_offset + data_bytes)?;
    let data = data_bytes.min(u32::MAX as u64 - 36) as u32;
    f.seek(SeekFrom::Start(4))?;
    f.write_all(&((info.data_offset as u32 - 8) + data).to_le_bytes())?;
    f.seek(SeekFrom::Start(info.data_offset - 4))?;
    f.write_all(&data.to_le_bytes())?;
    f.sync_all()?;
    Ok(WavInfo { declared_bytes: data_bytes, file_bytes: info.data_offset + data_bytes, ..info })
}
