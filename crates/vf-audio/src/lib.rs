//! Mic capture with pre-roll, loopback capture, resampling, level metering and crash-safe WAV writing.

mod capture;
pub mod decode;
mod devices;
mod level;
pub mod playback;
mod resample;
mod wav;

pub use capture::{LoopbackSource, MicSource};
pub use devices::{DeviceWatch, list_devices, watch_devices};
pub use level::LevelMeter;
pub use resample::Resampler;
pub use wav::{WavWriter, repair_mono};
