#![allow(dead_code, reason = "shared by several test binaries; each uses a subset")]

use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use tokio::sync::mpsc::Sender;
use tokio::sync::mpsc::error::TrySendError;
use vf_core::{CaptureSource, DeviceInfo, DeviceKey, DeviceKind, PcmChunk, Result};
use vf_meetings::Clock;

/// Runs the recorder's writer in lockstep: each `advance` lets the writer finish exactly one step at the current time,
/// then moves time forward.
#[derive(Default)]
pub struct FakeClock {
    s: Mutex<Lockstep>,
    cv: Condvar,
}

#[derive(Default)]
struct Lockstep {
    now: u64,
    pending: u32,
    idle: bool,
    released: bool,
}

impl Clock for FakeClock {
    fn now_ms(&self) -> u64 {
        self.s.lock().unwrap().now
    }
    fn wait_ms(&self, _ms: u64) {
        let mut s = self.s.lock().unwrap();
        s.idle = true;
        self.cv.notify_all();
        while s.pending == 0 && !s.released {
            s = self.cv.wait(s).unwrap();
        }
        s.pending = s.pending.saturating_sub(1);
        s.idle = false;
    }
}

impl FakeClock {
    pub fn advance(&self, ms: u64) {
        let mut s = self.s.lock().unwrap();
        s.pending += 1;
        self.cv.notify_all();
        while s.pending > 0 || !s.idle {
            s = self.cv.wait(s).unwrap();
        }
        s.now += ms;
    }
    /// Lets the writer run freely (needed before `Recorder::stop`).
    pub fn release(&self) {
        self.s.lock().unwrap().released = true;
        self.cv.notify_all();
    }
}

#[derive(Clone, Default)]
pub struct Feed(Arc<Mutex<Option<Sender<PcmChunk>>>>);

impl Feed {
    pub fn send(&self, at_ms: u64, samples: Vec<f32>) {
        if let Some(tx) = self.0.lock().unwrap().as_ref() {
            // A recorder that has stopped by itself no longer listens.
            if let Err(TrySendError::Full(_)) = tx.try_send(PcmChunk { at_ms, samples }) {
                panic!("the recorder does not keep up");
            }
        }
    }
    pub fn is_open(&self) -> bool {
        self.0.lock().unwrap().is_some()
    }
}

pub struct FakeSource {
    info: DeviceInfo,
    feed: Feed,
    fail: bool,
}

impl FakeSource {
    pub fn create(kind: DeviceKind) -> (Box<dyn CaptureSource>, Feed) {
        let feed = Feed::default();
        let info =
            DeviceInfo { key: DeviceKey(format!("{kind:?}")), name: format!("fake {kind:?}"), kind, is_default: true };
        (Box::new(FakeSource { info, feed: feed.clone(), fail: false }), feed)
    }
    pub fn failing(kind: DeviceKind) -> Box<dyn CaptureSource> {
        let info = DeviceInfo { key: DeviceKey("x".into()), name: "broken".into(), kind, is_default: false };
        Box::new(FakeSource { info, feed: Feed::default(), fail: true })
    }
}

impl CaptureSource for FakeSource {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }
    fn start(&mut self, tx: Sender<PcmChunk>) -> Result<()> {
        if self.fail {
            anyhow::bail!("device busy");
        }
        *self.feed.0.lock().unwrap() = Some(tx);
        Ok(())
    }
    fn stop(&mut self) -> Result<()> {
        self.feed.0.lock().unwrap().take();
        Ok(())
    }
}

pub fn tmp(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("vf-meetings");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let _ = std::fs::remove_file(&path);
    path
}

/// Reads a PCM16 WAV written by the recorder: (channels, interleaved samples).
pub fn read_pcm16(path: &std::path::Path) -> (u16, Vec<i16>) {
    let info = vf_meetings::read_wav_info(path).unwrap();
    let bytes = std::fs::read(path).unwrap();
    let data = &bytes[info.data_offset as usize..][..(info.frames_on_disk() * info.block_align()) as usize];
    (info.channels, data.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect())
}
