use crate::{After, Fail, Install, Key};
use semver::Version;
use std::path::PathBuf;
use std::sync::Arc;
use vf_core::UpdateState;

pub struct Config {
    pub url: String,
    pub key: Key,
    pub current: Version,
    pub dir: PathBuf,
    pub install: Install,
    pub platform: String,
}

pub trait Host: Send + Sync {
    fn busy(&self) -> bool;
    fn changed(&self, state: &UpdateState);
}

pub struct Updater;

impl Updater {
    pub fn new(_: Config, _: Arc<dyn Host>) -> Updater {
        Updater
    }
    pub async fn run(&self, _asked: bool) {}
    pub fn state(&self) -> UpdateState {
        UpdateState::Idle
    }
    pub fn last_check(&self) -> Option<u64> {
        None
    }
    pub fn install(&self) -> Result<After, Fail> {
        Err(Fail)
    }
    pub fn stop(&self) {}
    pub async fn forget(&self) {}
}
