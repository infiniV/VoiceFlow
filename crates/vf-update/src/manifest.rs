use semver::Version;

pub struct Key;
pub struct Manifest;
pub struct Release;
pub struct File;
#[derive(Debug, PartialEq)]
pub enum Verdict {
    Nothing,
}
#[derive(Debug)]
pub struct Fail;

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("not built")
    }
}

impl Key {
    pub fn parse(_: &str) -> Option<Key> {
        Some(Key)
    }
}

pub fn judge(_: &Version) -> Verdict {
    Verdict::Nothing
}
