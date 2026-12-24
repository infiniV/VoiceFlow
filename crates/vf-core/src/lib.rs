//! Shared types, traits and the pure dictation reducer (CONTRACTS §3–§4).
//! No async runtime here, and no IO outside `profile`: every other crate depends on this one.

mod api;
mod caps;
mod chord;
mod dictation;
mod engine;
mod ids;
mod learning;
mod meetings;
mod profile;
mod settings;

pub use api::*;
pub use caps::*;
pub use chord::*;
pub use dictation::*;
pub use engine::*;
pub use ids::*;
pub use learning::*;
pub use meetings::*;
pub use profile::*;
pub use settings::*;

pub type Result<T> = anyhow::Result<T>;
