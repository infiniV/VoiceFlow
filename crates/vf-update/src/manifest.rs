//! What the server says, and whether to believe it.
//!
//! `{"release": "<text>", "signature": "<of that text>", "rollout": {"percent": 10}}`. The text is JSON too: the
//! version, and for each platform the address, size and SHA-256 of its file. So a signature covers which version it is
//! and every byte of it, and whoever holds the server can only choose how many get a real release. It can't
//! offer an old one as new.

use base64::{Engine, engine::general_purpose::STANDARD};
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Larger than any list will be.
pub const MAX_LIST: usize = 64 << 10;
/// Larger than any release will be.
const MAX_FILE: u64 = 1 << 30;

/// Why there is no update. Its text is for the user.
#[derive(Debug)]
pub enum Fail {
    Net(vf_net::Error),
    Status(u16),
    Unreadable,
    Signature,
    Old,
    Damaged,
    CutOff,
    NoRoom,
    Disk(std::io::Error),
    Busy,
    NothingReady,
    Install(String),
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Fail::Net(vf_net::Error::Offline) => write!(f, "{}", vf_net::Error::Offline),
            Fail::Net(_) | Fail::Status(_) => f.write_str("The update server did not answer. Try again later."),
            Fail::Unreadable => f.write_str("The answer of the update server could not be read. Nothing was changed."),
            Fail::Signature => f.write_str("The update is not signed by VoiceFlow, so it was refused."),
            Fail::Old => {
                f.write_str("The update server named an older version than it did before, so its answer was refused.")
            }
            Fail::Damaged => f.write_str("The downloaded file is not the one VoiceFlow signed, so it was thrown away."),
            Fail::CutOff => f.write_str("The download was cut off. The next check goes on from there."),
            Fail::NoRoom => f.write_str("There is not enough room on the disk for the update."),
            Fail::Disk(e) => write!(f, "The update could not be saved: {e}."),
            Fail::Busy => f.write_str("A dictation, meeting or file is still being worked on. Try again after it."),
            Fail::NothingReady => f.write_str("There is no update to install."),
            Fail::Install(why) => write!(f, "The update could not be installed: {why}. The old version is unchanged."),
        }
    }
}

impl std::error::Error for Fail {}

impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Fail {
        use std::io::ErrorKind::{FileTooLarge, QuotaExceeded, StorageFull};
        if matches!(e.kind(), StorageFull | QuotaExceeded | FileTooLarge) { Fail::NoRoom } else { Fail::Disk(e) }
    }
}

/// The key that signs releases, its public half.
pub struct Key(PublicKey);

impl Key {
    /// Reads what `tauri signer generate` puts into the `.pub` file. `None` for the text that is there until then.
    pub fn parse(text: &str) -> Option<Key> {
        let lines = STANDARD.decode(text.trim()).ok()?;
        PublicKey::decode(std::str::from_utf8(&lines).ok()?).ok().map(Key)
    }

    /// `signature` as `tauri signer sign` writes it.
    fn signed(&self, text: &str, signature: &str) -> bool {
        let read = || Signature::decode(std::str::from_utf8(&STANDARD.decode(signature.trim()).ok()?).ok()?).ok();
        read().is_some_and(|s| self.0.verify(text.as_bytes(), &s, false).is_ok())
    }
}

/// A release as it was signed. Kept beside the downloaded file, to check it again before it is installed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signed {
    release: String,
    signature: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Release {
    pub version: Version,
    /// By platform and package, such as `linux-x86_64-appimage`.
    pub files: BTreeMap<String, File>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct File {
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

impl Signed {
    pub fn open(&self, key: &Key) -> Result<Release, Fail> {
        if !key.signed(&self.release, &self.signature) {
            return Err(Fail::Signature);
        }
        let release: Release = serde_json::from_str(&self.release).map_err(|_| Fail::Unreadable)?;
        let hash = |h: &str| h.len() == 64 && h.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        let good = release.files.values().all(|f| hash(&f.sha256) && (1..=MAX_FILE).contains(&f.size));
        if good { Ok(release) } else { Err(Fail::Unreadable) }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Manifest {
    #[serde(flatten)]
    pub signed: Signed,
    rollout: Rollout,
}

#[derive(Debug, Clone, Deserialize)]
struct Rollout {
    percent: u8,
}

impl Manifest {
    pub fn read(bytes: &[u8]) -> Result<Manifest, Fail> {
        let m: Manifest = serde_json::from_slice(bytes).map_err(|_| Fail::Unreadable)?;
        if m.rollout.percent <= 100 { Ok(m) } else { Err(Fail::Unreadable) }
    }

    pub fn percent(&self) -> u8 {
        self.rollout.percent
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Not newer than what runs, or a test version for somebody who has none.
    Nothing,
    /// 0 percent: nobody gets it.
    Stopped,
    /// This copy's turn comes later.
    NotYet,
    /// Older than a release that was already named. An old list is being shown again.
    Old,
    Take,
}

/// `seen`: the newest release this copy was ever told of. `bucket`: 0 to 99, and `percent` of 10 is for 0 to 9.
pub fn judge(
    release: &Version,
    percent: u8,
    current: &Version,
    seen: Option<&Version>,
    bucket: u8,
    asked: bool,
) -> Verdict {
    if seen.is_some_and(|seen| release < seen) && release > current {
        Verdict::Old
    } else if release <= current || (current.pre.is_empty() && !release.pre.is_empty()) {
        Verdict::Nothing
    } else if percent == 0 {
        Verdict::Stopped
    } else if asked || bucket < percent {
        Verdict::Take
    } else {
        Verdict::NotYet
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_no_key_until_the_operator_makes_one() {
        assert!(Key::parse("").is_none() && Key::parse("aGVsbG8=").is_none());
        // Either the text that says so, or a key that can be read: a cut-off one would switch updates off for good.
        assert!(crate::KEY.starts_with("No key yet.") || Key::parse(crate::KEY).is_some());
    }

    #[test]
    fn verdicts() {
        let v = |s: &str| s.parse::<Version>().unwrap();
        let judge = |release: &str, percent, current: &str, seen: Option<&str>, bucket, asked| {
            super::judge(&v(release), percent, &v(current), seen.map(v).as_ref(), bucket, asked)
        };
        assert_eq!(judge("2.1.0", 5, "2.0.0", None, 4, false), Verdict::Take);
        assert_eq!(judge("2.1.0", 5, "2.0.0", None, 5, false), Verdict::NotYet);
        assert_eq!(judge("2.1.0", 5, "2.0.0", None, 99, true), Verdict::Take);
        assert_eq!(judge("2.1.0", 100, "2.0.0", None, 99, false), Verdict::Take);
        assert_eq!(judge("2.1.0", 0, "2.0.0", None, 0, true), Verdict::Stopped);
        assert_eq!(judge("2.10.0", 100, "2.9.0", Some("2.10.0"), 0, false), Verdict::Take);
        assert_eq!(judge("2.9.1", 100, "2.9.0", Some("2.10.0"), 0, true), Verdict::Old);
        // Installed by hand before it was offered: the list is behind, which is no attack.
        assert_eq!(judge("2.0.0", 100, "2.1.0", Some("2.1.0"), 0, true), Verdict::Nothing);
        // Somebody on a test version gets later test versions, and the finished one.
        assert_eq!(judge("2.1.0-beta.2", 100, "2.1.0-beta.1", None, 0, false), Verdict::Take);
        assert_eq!(judge("2.1.0", 100, "2.1.0-beta.1", None, 0, false), Verdict::Take);
        assert_eq!(judge("2.2.0-beta.1", 100, "2.1.0", None, 0, true), Verdict::Nothing);
    }
}
