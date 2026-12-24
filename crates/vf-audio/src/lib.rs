#![allow(unused_variables, dead_code)] // W0 stub: U1.audio removes this.
//! Mic capture with pre-roll, loopback capture, resampling, level metering and crash-safe WAV writing.

use std::path::Path;
use std::time::Instant;
use vf_core::{CaptureSource, DeviceInfo, DeviceKey, PcmChunk, Result};

/// The always-open mic stream. Keeps a 500 ms ring; `start` replays it first (R1).
pub struct MicSource {}

impl MicSource {
    /// Opens `device`, or the default input when `None` or when the key no longer exists.
    pub fn open(device: Option<&DeviceKey>) -> Result<MicSource> {
        todo!()
    }

    /// RMS level at no more than 30 Hz, only while started.
    pub fn levels(&self) -> tokio::sync::broadcast::Receiver<f32> {
        todo!()
    }
}

impl CaptureSource for MicSource {
    fn info(&self) -> &DeviceInfo {
        todo!()
    }
    fn start(&mut self, tx: tokio::sync::mpsc::Sender<PcmChunk>) -> Result<()> {
        todo!()
    }
    fn stop(&mut self) -> Result<()> {
        todo!()
    }
}

/// System-audio capture: PipeWire sink monitor on Linux, WASAPI loopback on Windows, Core Audio tap on macOS.
pub struct LoopbackSource {}

impl LoopbackSource {
    pub fn open(device: Option<&DeviceKey>) -> Result<LoopbackSource> {
        todo!()
    }
}

impl CaptureSource for LoopbackSource {
    fn info(&self) -> &DeviceInfo {
        todo!()
    }
    fn start(&mut self, tx: tokio::sync::mpsc::Sender<PcmChunk>) -> Result<()> {
        todo!()
    }
    fn stop(&mut self) -> Result<()> {
        todo!()
    }
}

/// Mics and loopback sources, keyed by stable name (R52).
pub fn list_devices() -> Result<Vec<DeviceInfo>> {
    todo!()
}

/// Calls back with the new device list on hotplug until the guard is dropped.
pub fn watch_devices(on_change: Box<dyn Fn(Vec<DeviceInfo>) + Send>) -> Result<DeviceWatch> {
    todo!()
}

pub struct DeviceWatch {}

/// Throttles RMS readings to at most `max_hz`.
pub struct LevelMeter {}

impl LevelMeter {
    pub fn new(max_hz: u32) -> LevelMeter {
        todo!()
    }

    /// Returns the RMS of everything fed since the last emission, if an emission is due.
    pub fn feed(&mut self, samples: &[f32], now: Instant) -> Option<f32> {
        todo!()
    }
}

/// Converts interleaved input at any rate and channel count to 16 kHz mono f32.
pub struct Resampler {}

impl Resampler {
    pub fn new(in_rate: u32, in_channels: u16) -> Result<Resampler> {
        todo!()
    }

    pub fn process(&mut self, interleaved: &[f32]) -> Vec<f32> {
        todo!()
    }
}

/// PCM16 WAV whose header is rewritten every 2 s, so a crash leaves a playable file (R37).
pub struct WavWriter {}

impl WavWriter {
    pub fn create(path: &Path, channels: u16, sample_rate: u32) -> Result<WavWriter> {
        todo!()
    }

    /// Samples are interleaved when `channels` is 2.
    pub fn write(&mut self, samples: &[f32]) -> Result<()> {
        todo!()
    }

    /// Returns the number of frames written.
    pub fn finalize(self) -> Result<u64> {
        todo!()
    }
}
