//! A microphone without a device. `call fake_mic '{"path":"/a.wav","delay_ms":300}'` plugs it in: it plays the file from
//! the moment it is opened, silent for the first `delay_ms`, then a quiet room. `{"path":null}` pulls it out. Takes that
//! With `"told":false` the app is not told, as in the 2 s before it looks at the devices again. Takes that
//! have no `audio` of their own hear it, through everything a real microphone goes through.

use crate::commands::AppError;
use crate::core::{Core, lock};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use vf_audio::{Devices, Feed, Link, MicSource};
use vf_core::{Channel, DeviceInfo, DeviceKey, DeviceKind, Result, SAMPLE_RATE};

#[derive(Clone)]
struct Plugged {
    pcm: Arc<Vec<f32>>,
    delay: Duration,
}

static PLUGGED: Mutex<Option<Plugged>> = Mutex::new(None);
static FEED: Mutex<Option<Feed>> = Mutex::new(None);

pub struct Pretend;

impl Devices for Pretend {
    fn list(&self) -> Result<Vec<(DeviceInfo, Link)>> {
        let info =
            DeviceInfo { key: DeviceKey("fake".into()), name: "Fake".into(), kind: DeviceKind::Mic, is_default: true };
        Ok(lock(&PLUGGED).iter().map(|_| (info.clone(), Link::BuiltIn)).collect())
    }

    fn open(&self, device: Option<&DeviceInfo>) -> Result<MicSource> {
        let plugged = lock(&PLUGGED).clone().ok_or_else(|| anyhow::anyhow!("no microphone"))?;
        let info = device.cloned().ok_or_else(|| anyhow::anyhow!("no microphone"))?;
        let (mic, feed) = MicSource::fed(info, SAMPLE_RATE, 1)?;
        *lock(&FEED) = Some(feed.clone());
        std::thread::spawn(move || play(&plugged, &feed));
        Ok(mic)
    }
}

fn play(plugged: &Plugged, feed: &Feed) {
    const STEP: usize = SAMPLE_RATE as usize / 100;
    std::thread::sleep(plugged.delay);
    let start = Instant::now();
    for i in 0usize.. {
        let room = |n: usize| if n.is_multiple_of(2) { 0.0005 } else { -0.0005 };
        let at = i * STEP;
        let chunk: Vec<f32> = (at..at + STEP).map(|n| plugged.pcm.get(n).copied().unwrap_or(0.0) + room(n)).collect();
        if !feed.push(&chunk, Instant::now()) {
            return;
        }
        std::thread::sleep((Duration::from_millis(10) * (i as u32 + 1)).saturating_sub(start.elapsed()));
    }
}

pub fn plug(core: &Core, path: Option<PathBuf>, delay_ms: u64, told: bool) -> std::result::Result<(), AppError> {
    let plugged = match path {
        Some(p) => {
            let pcm = vf_stt::worker::read_wav(&p, Channel::Mono)
                .map_err(|e| AppError::new("bad_args", format!("{}: {e:?}", p.display())))?;
            Some(Plugged { pcm: Arc::new(pcm), delay: Duration::from_millis(delay_ms) })
        }
        None => None,
    };
    *lock(&PLUGGED) = plugged;
    if let Some(feed) = lock(&FEED).take() {
        feed.unplug();
    }
    if told {
        core.mics.choose(None);
    }
    Ok(())
}
