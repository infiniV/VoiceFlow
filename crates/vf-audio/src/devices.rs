use cpal::traits::{DeviceTrait, HostTrait};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Duration;
use vf_core::{DeviceInfo, DeviceKey, DeviceKind, Result};

const POLL: Duration = Duration::from_secs(2);

/// PipeWire host devices that follow the default instead of naming a node.
pub(crate) const PIPEWIRE_DEFAULT_SINK: &str = "sink_default";
const PIPEWIRE_SYNTHETIC: [&str; 3] = [PIPEWIRE_DEFAULT_SINK, "input_default", "output_default"];

pub(crate) fn key_of(device: &cpal::Device) -> Option<String> {
    device.id().ok().map(|id| id.id().to_string())
}

pub(crate) fn name_of(device: &cpal::Device) -> String {
    device.description().map(|d| d.name().to_string()).unwrap_or_else(|_| device.to_string())
}

pub(crate) fn find(host: &cpal::Host, key: &str, pred: impl Fn(&cpal::Device) -> bool) -> Option<cpal::Device> {
    host.devices().ok()?.find(|d| pred(d) && key_of(d).as_deref() == Some(key))
}

/// The host used for listing. On Linux the Pulse API (served by pipewire-pulse) lists only real
/// sources and sinks and knows the defaults; node names are identical under both hosts.
fn listing_host() -> cpal::Host {
    #[cfg(target_os = "linux")]
    if let Ok(host) = cpal::host_from_id(cpal::HostId::PulseAudio) {
        return host;
    }
    cpal::default_host()
}

fn kind_of(host: cpal::HostId, device: &cpal::Device, key: &str) -> Option<DeviceKind> {
    let (input, output) = (device.supports_input(), device.supports_output());
    match host.name() {
        "PulseAudio" if key.ends_with(".monitor") => None,
        "PipeWire" | "PulseAudio" if output => Some(DeviceKind::Loopback),
        "ALSA" | "PipeWire" | "PulseAudio" => input.then_some(DeviceKind::Mic),
        "CoreAudio" if output && !input => Some(DeviceKind::Loopback),
        _ if input => Some(DeviceKind::Mic),
        _ if output => Some(DeviceKind::Loopback),
        _ => None,
    }
}

fn list_with(host: &cpal::Host) -> Result<Vec<DeviceInfo>> {
    let default_in = host.default_input_device().and_then(|d| key_of(&d));
    let default_out = host.default_output_device().and_then(|d| key_of(&d));
    let mut out = Vec::new();
    for device in host.devices()? {
        let Some(key) = key_of(&device) else { continue };
        if host.id().name() == "PipeWire" && PIPEWIRE_SYNTHETIC.contains(&key.as_str()) {
            continue;
        }
        let Some(kind) = kind_of(host.id(), &device, &key) else { continue };
        let is_default = match kind {
            DeviceKind::Mic => default_in.as_deref() == Some(key.as_str()),
            DeviceKind::Loopback => default_out.as_deref() == Some(key.as_str()),
        };
        out.push(DeviceInfo { name: name_of(&device), key: DeviceKey(key), kind, is_default });
    }
    Ok(out)
}

/// Mics and loopback sources, keyed by stable name (R52).
pub fn list_devices() -> Result<Vec<DeviceInfo>> {
    list_with(&listing_host())
}

/// Calls back with the new device list on hotplug until the guard is dropped.
pub fn watch_devices(on_change: Box<dyn Fn(Vec<DeviceInfo>) + Send>) -> Result<DeviceWatch> {
    let (stop, stopped) = mpsc::channel::<()>();
    let thread = std::thread::Builder::new().name("vf-audio-devices".into()).spawn(move || {
        let mut host = listing_host();
        let mut last = list_with(&host).unwrap_or_default();
        while let Err(mpsc::RecvTimeoutError::Timeout) = stopped.recv_timeout(POLL) {
            if host.id().name() == "PipeWire" {
                host = listing_host();
            }
            match list_with(&host) {
                Ok(now) if now != last => {
                    on_change(now.clone());
                    last = now;
                }
                Ok(_) => {}
                Err(e) => log::warn!("device list failed: {e}"),
            }
        }
    })?;
    Ok(DeviceWatch { stop: Some(stop), thread: Some(thread) })
}

pub struct DeviceWatch {
    stop: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for DeviceWatch {
    fn drop(&mut self) {
        self.stop.take();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
