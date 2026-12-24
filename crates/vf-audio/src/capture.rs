use crate::devices::{self, find, key_of, name_of};
use crate::{LevelMeter, Resampler};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, mpsc};
use vf_core::{CaptureSource, DeviceInfo, DeviceKey, DeviceKind, PcmChunk, Result, SAMPLE_RATE};

const PREROLL_MS: u64 = 500;
const LEVEL_HZ: u32 = 30;
const OPEN_TIMEOUT: Duration = Duration::from_secs(3);

/// Routes device audio: raw into the pre-roll ring while idle (no resampling), resampled to the
/// session channel while started.
pub(crate) struct Core {
    in_rate: u32,
    in_channels: u16,
    resampler: Resampler,
    ring: VecDeque<f32>,
    ring_cap: usize,
    tx: Option<mpsc::Sender<PcmChunk>>,
    sent: u64,
    meter: LevelMeter,
    levels: broadcast::Sender<f32>,
}

impl Core {
    pub(crate) fn new(preroll_ms: u64, in_rate: u32, in_channels: u16, levels: broadcast::Sender<f32>) -> Result<Core> {
        let frames = (preroll_ms * u64::from(in_rate) / 1000) as usize;
        let ring_cap = frames * usize::from(in_channels);
        Ok(Core {
            in_rate,
            in_channels,
            resampler: Resampler::new(in_rate, in_channels)?,
            ring: VecDeque::with_capacity(ring_cap),
            ring_cap,
            tx: None,
            sent: 0,
            meter: LevelMeter::new(LEVEL_HZ),
            levels,
        })
    }

    /// Replays the ring as the first chunk at 0 ms; live audio follows on the same sample clock.
    pub(crate) fn start(&mut self, tx: mpsc::Sender<PcmChunk>) {
        self.sent = 0;
        self.meter = LevelMeter::new(LEVEL_HZ);
        self.tx = Some(tx);
        if let Ok(fresh) = Resampler::new(self.in_rate, self.in_channels) {
            self.resampler = fresh;
        }
        if !self.ring.is_empty() {
            let raw: Vec<f32> = self.ring.drain(..).collect();
            let samples = self.resampler.process(&raw);
            self.send(samples, Instant::now());
        }
    }

    pub(crate) fn stop(&mut self) {
        self.tx = None;
    }

    /// Interleaved samples at the device rate and channel count.
    pub(crate) fn push(&mut self, interleaved: &[f32], now: Instant) {
        if self.tx.is_some() {
            let samples = self.resampler.process(interleaved);
            if !samples.is_empty() {
                self.send(samples, now);
            }
            return;
        }
        if self.ring_cap == 0 {
            return;
        }
        let ch = usize::from(self.in_channels);
        let keep = interleaved.len().min(self.ring_cap) / ch * ch;
        let overflow = (self.ring.len() + keep).saturating_sub(self.ring_cap);
        self.ring.drain(..overflow.min(self.ring.len()));
        self.ring.extend(&interleaved[interleaved.len() - keep..]);
    }

    fn send(&mut self, samples: Vec<f32>, now: Instant) {
        let Some(tx) = self.tx.as_ref() else { return };
        if let Some(rms) = self.meter.feed(&samples, now) {
            let _ = self.levels.send(rms);
        }
        let at_ms = self.sent * 1000 / u64::from(SAMPLE_RATE);
        self.sent += samples.len() as u64;
        match tx.try_send(PcmChunk { at_ms, samples }) {
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(c)) => {
                log::warn!("capture: consumer behind, dropped {} samples at {at_ms} ms", c.samples.len())
            }
            Err(mpsc::error::TrySendError::Closed(_)) => self.tx = None,
        }
    }
}

fn lock(core: &Mutex<Core>) -> std::sync::MutexGuard<'_, Core> {
    core.lock().unwrap_or_else(PoisonError::into_inner)
}

fn build_typed<T>(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    core: Arc<Mutex<Core>>,
) -> Result<cpal::Stream>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let mut buf: Vec<f32> = Vec::new();
    let stream = device.build_input_stream::<T, _, _>(
        config.config(),
        move |data: &[T], _| {
            buf.clear();
            buf.extend(data.iter().map(|&s| <f32 as cpal::FromSample<T>>::from_sample_(s)));
            lock(&core).push(&buf, Instant::now());
        },
        |e| log::warn!("capture stream: {e}"),
        Some(OPEN_TIMEOUT),
    )?;
    Ok(stream)
}

fn build_stream(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    core: Arc<Mutex<Core>>,
) -> Result<cpal::Stream> {
    use cpal::SampleFormat as F;
    let stream = match config.sample_format() {
        F::F32 => build_typed::<f32>(device, config, core),
        F::I16 => build_typed::<i16>(device, config, core),
        F::I32 => build_typed::<i32>(device, config, core),
        F::U16 => build_typed::<u16>(device, config, core),
        F::U8 => build_typed::<u8>(device, config, core),
        F::I8 => build_typed::<i8>(device, config, core),
        F::F64 => build_typed::<f64>(device, config, core),
        other => anyhow::bail!("unsupported sample format {other:?}"),
    }?;
    stream.play()?;
    Ok(stream)
}

fn describe(device: &cpal::Device, kind: DeviceKind, requested: Option<&DeviceKey>) -> DeviceInfo {
    let listed = devices::list_devices().unwrap_or_default();
    let found = listed.into_iter().find(|d| d.kind == kind && requested.map_or(d.is_default, |k| d.key == *k));
    found.unwrap_or_else(|| DeviceInfo {
        key: DeviceKey(key_of(device).unwrap_or_default()),
        name: name_of(device),
        kind,
        is_default: requested.is_none(),
    })
}

/// The always-open mic stream. Keeps a 500 ms ring; `start` replays it first (R1).
pub struct MicSource {
    info: DeviceInfo,
    core: Arc<Mutex<Core>>,
    levels: broadcast::Sender<f32>,
    _stream: cpal::Stream,
}

impl MicSource {
    /// Opens `device`, or the default input when `None` or when the key no longer exists.
    pub fn open(device: Option<&DeviceKey>) -> Result<MicSource> {
        let host = cpal::default_host();
        let named = device.and_then(|k| {
            let found = find(&host, &k.0, |d| d.supports_input());
            if found.is_none() {
                log::warn!("mic {k:?} not found, using the default input");
            }
            found
        });
        let requested = named.as_ref().and(device);
        let dev = match named {
            Some(d) => d,
            None => host.default_input_device().ok_or_else(|| anyhow::anyhow!("no input device"))?,
        };
        let config = dev.default_input_config()?;
        let (levels, _) = broadcast::channel(16);
        let core =
            Arc::new(Mutex::new(Core::new(PREROLL_MS, config.sample_rate(), config.channels(), levels.clone())?));
        let stream = build_stream(&dev, &config, core.clone())?;
        let info = describe(&dev, DeviceKind::Mic, requested);
        log::info!("mic open: {} ({:?} on {})", info.name, config, host.id().name());
        Ok(MicSource { info, core, levels, _stream: stream })
    }

    /// RMS level at no more than 30 Hz, only while started.
    pub fn levels(&self) -> broadcast::Receiver<f32> {
        self.levels.subscribe()
    }
}

impl CaptureSource for MicSource {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }
    fn start(&mut self, tx: mpsc::Sender<PcmChunk>) -> Result<()> {
        lock(&self.core).start(tx);
        Ok(())
    }
    fn stop(&mut self) -> Result<()> {
        lock(&self.core).stop();
        Ok(())
    }
}

/// System-audio capture: PipeWire sink monitor on Linux, WASAPI loopback on Windows, Core Audio tap on macOS.
pub struct LoopbackSource {
    info: DeviceInfo,
    device: cpal::Device,
    config: cpal::SupportedStreamConfig,
    core: Arc<Mutex<Core>>,
    stream: Option<cpal::Stream>,
}

impl LoopbackSource {
    /// Resolves `device` (a sink key from `list_devices`) or the default output. Capture begins at `start`.
    pub fn open(device: Option<&DeviceKey>) -> Result<LoopbackSource> {
        let host = cpal::default_host();
        let (dev, config, requested) = loopback_device(&host, device)?;
        let (levels, _) = broadcast::channel(1);
        let info = describe(&dev, DeviceKind::Loopback, requested);
        log::info!("loopback open: {} ({:?} on {})", info.name, config, host.id().name());
        let core = Arc::new(Mutex::new(Core::new(0, config.sample_rate(), config.channels(), levels)?));
        Ok(LoopbackSource { info, device: dev, config, core, stream: None })
    }
}

/// Linux: an input stream on a PipeWire sink sets `stream.capture.sink=true` (the synthetic
/// default sink follows the default); under Pulse it is the sink's `.monitor` source.
#[cfg(target_os = "linux")]
fn loopback_device<'k>(
    host: &cpal::Host,
    key: Option<&'k DeviceKey>,
) -> Result<(cpal::Device, cpal::SupportedStreamConfig, Option<&'k DeviceKey>)> {
    let named = |name: &str| find(host, name, |d| d.supports_input());
    let (dev, requested) = match host.id().name() {
        "PipeWire" => match key.and_then(|k| named(&k.0)) {
            Some(d) => (d, key),
            None => (named(devices::PIPEWIRE_DEFAULT_SINK).ok_or_else(|| anyhow::anyhow!("no default sink"))?, None),
        },
        "PulseAudio" => match key.and_then(|k| named(&format!("{}.monitor", k.0))) {
            Some(d) => (d, key),
            None => {
                let sink = host.default_output_device().and_then(|d| key_of(&d));
                let monitor = sink.and_then(|s| named(&format!("{s}.monitor")));
                (monitor.ok_or_else(|| anyhow::anyhow!("no default sink monitor"))?, None)
            }
        },
        other => anyhow::bail!("system-audio capture needs PipeWire or PulseAudio, host is {other}"),
    };
    let config = dev.default_input_config()?;
    Ok((dev, config, requested))
}

/// Windows WASAPI loopback and macOS Core Audio process tap: cpal opens an input stream on a
/// render device as loopback, at the device mix format; `Resampler` downmixes.
#[cfg(not(target_os = "linux"))]
fn loopback_device<'k>(
    host: &cpal::Host,
    key: Option<&'k DeviceKey>,
) -> Result<(cpal::Device, cpal::SupportedStreamConfig, Option<&'k DeviceKey>)> {
    let named = key.and_then(|k| find(host, &k.0, |d| d.supports_output()));
    let requested = named.as_ref().and(key);
    let dev = match named {
        Some(d) => d,
        None => host.default_output_device().ok_or_else(|| anyhow::anyhow!("no output device"))?,
    };
    let config = dev.default_output_config()?;
    Ok((dev, config, requested))
}

impl CaptureSource for LoopbackSource {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }
    fn start(&mut self, tx: mpsc::Sender<PcmChunk>) -> Result<()> {
        lock(&self.core).start(tx);
        if self.stream.is_none() {
            match build_stream(&self.device, &self.config, self.core.clone()) {
                Ok(stream) => self.stream = Some(stream),
                Err(e) => {
                    lock(&self.core).stop();
                    return Err(e);
                }
            }
        }
        Ok(())
    }
    fn stop(&mut self) -> Result<()> {
        self.stream = None;
        lock(&self.core).stop();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn core(preroll_ms: u64) -> Core {
        Core::new(preroll_ms, SAMPLE_RATE, 1, broadcast::channel(4).0).unwrap()
    }

    #[test]
    fn preroll_replays_last_500ms_in_order_then_live() {
        let mut c = core(500);
        let now = Instant::now();
        let all: Vec<f32> = (0..12_000).map(|i| i as f32).collect();
        for block in all.chunks(160) {
            c.push(block, now);
        }
        let (tx, mut rx) = mpsc::channel(16);
        c.start(tx);
        c.push(&[-1.0; 160], now);
        c.push(&[-2.0; 160], now);
        let first = rx.try_recv().unwrap();
        assert_eq!(first.at_ms, 0);
        assert_eq!(first.samples, all[4_000..].to_vec());
        let live = rx.try_recv().unwrap();
        assert_eq!((live.at_ms, live.samples[0]), (500, -1.0));
        let next = rx.try_recv().unwrap();
        assert_eq!((next.at_ms, next.samples[0]), (510, -2.0));
    }

    #[test]
    fn preroll_holds_only_audio_since_stop() {
        let mut c = core(500);
        let now = Instant::now();
        let (tx, mut rx) = mpsc::channel(16);
        c.start(tx);
        c.push(&[1.0; 800], now);
        c.stop();
        c.push(&[2.0; 1_600], now);
        let (tx2, mut rx2) = mpsc::channel(16);
        c.start(tx2);
        assert_eq!(rx.try_recv().unwrap().samples, vec![1.0; 800]);
        let replay = rx2.try_recv().unwrap();
        assert_eq!((replay.at_ms, replay.samples), (0, vec![2.0; 1_600]));
        assert!(rx2.try_recv().is_err());
    }

    #[test]
    fn preroll_single_oversized_push_keeps_newest() {
        let mut c = core(500);
        c.push(&(0..20_000).map(|i| i as f32).collect::<Vec<_>>(), Instant::now());
        let (tx, mut rx) = mpsc::channel(4);
        c.start(tx);
        let replay = rx.try_recv().unwrap().samples;
        assert_eq!((replay.len(), replay[0], replay[7_999]), (8_000, 12_000.0, 19_999.0));
    }

    #[test]
    fn zero_preroll_and_full_channel_keep_clock() {
        let mut c = core(0);
        let now = Instant::now();
        c.push(&[1.0; 160], now);
        let (tx, mut rx) = mpsc::channel(1);
        c.start(tx);
        c.push(&[2.0; 160], now);
        c.push(&[3.0; 160], now);
        c.push(&[4.0; 160], now);
        assert_eq!(rx.try_recv().unwrap().samples[0], 2.0);
        c.push(&[5.0; 160], now);
        let after_drop = rx.try_recv().unwrap();
        assert_eq!((after_drop.at_ms, after_drop.samples[0]), (30, 5.0));
    }

    #[test]
    fn levels_only_while_started() {
        let (levels, mut rx) = broadcast::channel(8);
        let mut c = Core::new(500, SAMPLE_RATE, 1, levels).unwrap();
        let t0 = Instant::now();
        c.push(&[0.5; 160], t0);
        assert!(rx.try_recv().is_err());
        let (tx, _keep) = mpsc::channel(8);
        c.start(tx);
        assert!((rx.try_recv().unwrap() - 0.5).abs() < 1e-6);
    }

    #[test]
    fn preroll_at_device_rate_is_resampled_on_start() {
        let mut c = Core::new(500, 48_000, 2, broadcast::channel(4).0).unwrap();
        let now = Instant::now();
        for _ in 0..100 {
            c.push(&[0.25; 960], now);
        }
        let (tx, mut rx) = mpsc::channel(4);
        c.start(tx);
        let replay = rx.try_recv().unwrap();
        assert_eq!(replay.at_ms, 0);
        assert!((7_500..=8_000).contains(&replay.samples.len()), "{}", replay.samples.len());
        assert!((replay.samples[replay.samples.len() / 2] - 0.25).abs() < 0.01);
    }
}
