//! Mic capture with pre-roll, loopback capture, resampling, level metering and crash-safe WAV writing.

mod capture;
pub mod decode;
mod devices;
pub mod first_word;
mod level;
mod mics;
pub mod playback;
mod resample;
mod wav;

pub use capture::{Feed, LoopbackSource, MicSource};
pub use devices::{DeviceWatch, Link, list_devices, list_mics, watch_devices};
pub use level::LevelMeter;
pub use mics::{Capture, Devices, Judged, Mics, Skipped, System};
pub use resample::Resampler;
pub use wav::{WavWriter, repair_mono};
