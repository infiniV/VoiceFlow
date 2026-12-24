//! Updates: which release this copy gets, a download that gives way to the user, and putting it in place.
//!
//! Tauri's plugin is not used. It has its own HTTP client, which would go around the offline switch in vf-net, and its
//! manifest is not signed: whoever serves it could pass off an old release as a new one. Here the list of files, sizes
//! and hashes is signed together with the version, and the percentage is all that the server alone decides.
//!
//! The request is the same for every copy of a version. The number that decides when a copy's turn comes stays in
//! `updates/state.json` in the data folder.

mod install;
mod manifest;
mod updater;

pub use install::{After, Install};
pub use manifest::{Fail, File, Key, Manifest, Release, Verdict, judge};
pub use updater::{Config, Host, Updater};

/// What the operator puts in place of the text in this file is the public half of the key that signs releases.
pub const KEY: &str = include_str!("../update-key.pub");
