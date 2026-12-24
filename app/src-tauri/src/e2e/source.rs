//! File-backed capture for Meeting Mode: a device key `file:/abs/path.wav` opens a source that plays the WAV (any
//! rate/channels, mixed to 16 kHz mono) in real time, then silence until stopped, so the recorder's clock-aligned
//! lanes behave as with a live device. Nothing is opened on the sound server.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use vf_core::{CaptureSource, DeviceInfo, DeviceKey, DeviceKind, PcmChunk, SAMPLE_RATE};

pub const PREFIX: &str = "file:";
const CHUNK_MS: u64 = 100;

/// The WAV path of a `file:` device key.
pub fn file_key(key: &DeviceKey) -> Option<PathBuf> {
    key.0.strip_prefix(PREFIX).filter(|p| !p.is_empty()).map(PathBuf::from)
}

pub struct FileSource {
    info: DeviceInfo,
    pcm: Arc<Vec<f32>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl FileSource {
    pub fn open(kind: DeviceKind, path: &Path) -> anyhow::Result<FileSource> {
        let pcm = vf_stt::worker::read_wav(path, vf_core::Channel::Mono)
            .map_err(|e| anyhow::anyhow!("audio file {}: {e:?}", path.display()))?;
        log::info!("e2e {kind:?} source {} ({} samples)", path.display(), pcm.len());
        let info = DeviceInfo {
            key: DeviceKey(format!("{PREFIX}{}", path.display())),
            name: format!("file {}", path.display()),
            kind,
            is_default: false,
        };
        Ok(FileSource { info, pcm: Arc::new(pcm), stop: Arc::new(AtomicBool::new(false)), thread: None })
    }
}

impl CaptureSource for FileSource {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn start(&mut self, tx: mpsc::Sender<PcmChunk>) -> vf_core::Result<()> {
        self.stop.store(false, Ordering::Relaxed);
        let (pcm, stop) = (self.pcm.clone(), self.stop.clone());
        let end = serde_json::json!({ "path": self.info.key.0.trim_start_matches(PREFIX), "kind": self.info.kind });
        let step = (SAMPLE_RATE as u64 * CHUNK_MS / 1000) as usize;
        self.thread = Some(std::thread::spawn(move || {
            let start = Instant::now();
            let silence = vec![0.0f32; step];
            for i in 0u64.. {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let from = i as usize * step;
                if from >= pcm.len() && from < pcm.len() + step {
                    super::events::note("AudioFileEnd", end.clone());
                }
                let samples =
                    if from < pcm.len() { pcm[from..(from + step).min(pcm.len())].to_vec() } else { silence.clone() };
                let at_ms = i * CHUNK_MS;
                if tx.blocking_send(PcmChunk { at_ms, samples }).is_err() {
                    return;
                }
                if let Some(wait) = Duration::from_millis(at_ms + CHUNK_MS).checked_sub(start.elapsed()) {
                    std::thread::sleep(wait);
                }
            }
        }));
        Ok(())
    }

    fn stop(&mut self) -> vf_core::Result<()> {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_keys_parse() {
        assert_eq!(file_key(&DeviceKey("file:/tmp/a.wav".into())), Some(PathBuf::from("/tmp/a.wav")));
        assert_eq!(file_key(&DeviceKey("file:".into())), None);
        assert_eq!(file_key(&DeviceKey("alsa_input.pci".into())), None);
    }

    #[test]
    fn plays_the_file_then_silence_until_stopped() {
        let path = std::env::temp_dir().join(format!("vf-e2e-src-{}.wav", std::process::id()));
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&path, spec).unwrap();
        for _ in 0..1_600 * 2 {
            w.write_sample(i16::MAX / 2).unwrap();
            w.write_sample(i16::MAX / 2).unwrap();
        }
        w.finalize().unwrap();
        let mut src = FileSource::open(DeviceKind::Loopback, &path).unwrap();
        assert_eq!(src.info().kind, DeviceKind::Loopback);
        let (tx, mut rx) = mpsc::channel(16);
        src.start(tx).unwrap();
        let chunks: Vec<PcmChunk> = (0..3).map(|_| rx.blocking_recv().unwrap()).collect();
        src.stop().unwrap();
        assert_eq!(chunks.iter().map(|c| c.at_ms).collect::<Vec<_>>(), [0, 100, 200]);
        assert!(chunks[0].samples.iter().all(|&s| (s - 0.5).abs() < 0.01), "stereo mixed to mono");
        assert_eq!(chunks[1].samples.len(), 1_600);
        assert!(chunks[2].samples.iter().all(|&s| s == 0.0), "silence after the end");
        std::fs::remove_file(&path).unwrap();
    }
}
