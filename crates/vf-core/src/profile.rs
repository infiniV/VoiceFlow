//! Where this copy of VoiceFlow keeps its things and what it calls itself. Everything that names a place or an identity
//! asks here (`scripts/lint-repo.mjs` checks), so a build from a checkout can't touch an installed one.
//!
//! - release: only builds made with `VOICEFLOW_CHANNEL=release`, which the release scripts set.
//! - dev: every other build.
//! - test: any build started with `VOICEFLOW_DATA_DIR`. Two folders are two test profiles.
//!
//! Unlike the rest of this crate it reads the environment and the disk.

use crate::Paths;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

const RELEASE_APP_ID: &str = "io.github.infiniv.VoiceFlow";
const RELEASE_FOLDER: &str = "VoiceFlow";
const V1_FOLDER: &str = ".VoiceFlow";
const V1_DB: &str = "VoiceFlow.db";
const DATA_DIR_VAR: &str = "VOICEFLOW_DATA_DIR";
const V1_DB_VAR: &str = "VOICEFLOW_V1_DB";

const BUILT_FOR_RELEASE: bool = match option_env!("VOICEFLOW_CHANNEL") {
    None => false,
    Some(c) => match c.as_bytes() {
        b"release" => true,
        b"" | b"dev" => false,
        _ => panic!("VOICEFLOW_CHANNEL is release or dev"),
    },
};
/// `scripts/release/is-release.sh` looks for this in a built program.
const MARK: &str = if BUILT_FOR_RELEASE { "voiceflow-channel=release" } else { "voiceflow-channel=dev" };

/// The channel this program was built for, as the words the release scripts look for.
pub fn channel_mark() -> &'static str {
    std::hint::black_box(MARK)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileKind {
    Release,
    Dev,
    Test,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub kind: ProfileKind,
    /// What the window, the tray and key descriptions say.
    pub name: &'static str,
    /// The database, settings, models, audio and logs live here.
    pub data_dir: PathBuf,
    /// Names the program to the portal, the bus, the single-instance lock and the webview's own folder.
    pub app_id: String,
    places: Places,
}

/// The folders of the person signed in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Places {
    data_local: Option<PathBuf>,
    home: Option<PathBuf>,
}

impl Places {
    fn release_dir(&self) -> PathBuf {
        self.data_local.clone().unwrap_or_else(std::env::temp_dir).join(RELEASE_FOLDER)
    }
    fn v1_dir(&self) -> Option<PathBuf> {
        self.home.as_ref().map(|h| h.join(V1_FOLDER))
    }
}

impl Profile {
    pub fn current() -> &'static Profile {
        static CURRENT: OnceLock<Profile> = OnceLock::new();
        CURRENT.get_or_init(|| {
            let places = Places { data_local: dirs::data_local_dir(), home: dirs::home_dir() };
            Profile::resolve(BUILT_FOR_RELEASE, env_path(DATA_DIR_VAR), places)
        })
    }

    fn resolve(built_for_release: bool, data_dir: Option<PathBuf>, places: Places) -> Profile {
        let release = places.release_dir();
        let data_dir = data_dir.map(|d| std::path::absolute(&d).unwrap_or(d));
        match data_dir {
            Some(dir) if !(built_for_release && real(&dir) == real(&release)) => Profile {
                kind: ProfileKind::Test,
                name: "VoiceFlow Test",
                app_id: format!("{RELEASE_APP_ID}.e2e_{:016x}", fnv1a(dir.to_string_lossy().as_bytes())),
                data_dir: dir,
                places,
            },
            None if !built_for_release => Profile {
                kind: ProfileKind::Dev,
                name: "VoiceFlow Dev",
                data_dir: release.with_file_name(format!("{RELEASE_FOLDER}-dev")),
                app_id: format!("{RELEASE_APP_ID}.Dev"),
                places,
            },
            _ => Profile {
                kind: ProfileKind::Release,
                name: "VoiceFlow",
                data_dir: release,
                app_id: RELEASE_APP_ID.into(),
                places,
            },
        }
    }

    pub fn paths(&self) -> Paths {
        Paths::under(self.data_dir.clone())
    }

    /// The keyring service that holds the API keys. `None`: they stay in a private file in the data folder.
    pub fn keyring(&self) -> Option<&'static str> {
        match self.kind {
            ProfileKind::Release => Some("VoiceFlow"),
            ProfileKind::Dev => Some("VoiceFlow-dev"),
            ProfileKind::Test => None,
        }
    }

    /// Only an installed VoiceFlow may start when the computer does.
    pub fn starts_at_login(&self) -> bool {
        self.kind == ProfileKind::Release
    }

    /// The database of VoiceFlow 1 this profile may copy from. Only the release profile looks in the home folder.
    pub fn v1_db(&self) -> Option<PathBuf> {
        env_path(V1_DB_VAR).or_else(|| match self.kind {
            ProfileKind::Release => self.places.v1_dir().map(|d| d.join(V1_DB)),
            _ => None,
        })
    }

    /// A build from a checkout, on a computer that also has the history of an installed VoiceFlow. Looks only whether
    /// that folder exists.
    pub fn beside_release(&self) -> bool {
        self.kind == ProfileKind::Dev && self.places.release_dir().is_dir()
    }

    /// Why this profile must not start: its folder is, holds or lies in one that belongs to someone else.
    pub fn refusal(&self) -> Option<String> {
        if self.kind == ProfileKind::Release {
            return None;
        }
        let mine = real(&self.data_dir);
        [Some(self.places.release_dir()), self.places.v1_dir()].into_iter().flatten().map(|d| real(&d)).find_map(|d| {
            (mine.starts_with(&d) || d.starts_with(&mine)).then(|| {
                format!("{} would mix with the history in {}, so choose another folder.", mine.display(), d.display())
            })
        })
    }
}

fn env_path(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Stable across runs and Rust versions (unlike `DefaultHasher`), so a client computes the same id as the server.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// `path` with every link resolved, also when its last part does not exist yet.
fn real(path: &Path) -> PathBuf {
    let mut missing = Vec::new();
    let mut at = path;
    loop {
        if let Ok(found) = at.canonicalize() {
            return missing.iter().rev().fold(found, |mut p, c| {
                match c {
                    Component::ParentDir => drop(p.pop()),
                    c => p.push(c),
                }
                p
            });
        }
        let Some(last) = at.components().next_back() else { return path.to_path_buf() };
        missing.push(last);
        let Some(up) = at.parent() else { return path.to_path_buf() };
        at = up;
    }
}

/// Deletes the file `path` (relative to `root`, or absolute) if it is really inside `root`. Says whether it did. A file
/// elsewhere, behind `..` or behind a link out of the folder is left alone.
pub fn remove_inside(root: &Path, path: &Path) -> io::Result<bool> {
    let path = root.join(path);
    let found = match path.canonicalize() {
        Ok(found) => found,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    if !found.starts_with(root.canonicalize()?) || !found.is_file() {
        return Ok(false);
    }
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        r => r.map(|()| true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(home: &Path) -> Places {
        Places { data_local: Some(home.join("share")), home: Some(home.into()) }
    }

    #[test]
    fn profiles_share_no_place_and_no_name() {
        let home = tempfile::tempdir().unwrap();
        let at = |release, dir: Option<&str>| {
            Profile::resolve(release, dir.map(|d| home.path().join(d)), places(home.path()))
        };
        let all = [at(true, None), at(false, None), at(true, Some("a")), at(false, Some("b"))];
        assert_eq!(all.each_ref().map(|p| p.kind), {
            use ProfileKind::*;
            [Release, Dev, Test, Test]
        });
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a.data_dir, b.data_dir);
                assert!(!a.data_dir.starts_with(&b.data_dir) && !b.data_dir.starts_with(&a.data_dir));
                assert_ne!(a.app_id, b.app_id);
                assert!(a.keyring().is_none() || a.keyring() != b.keyring());
            }
            assert_eq!(a.starts_at_login(), i == 0);
            assert_eq!(a.refusal(), None);
            assert!(a.app_id.split('.').all(|e| !e.is_empty() && !e.starts_with(|c: char| c.is_ascii_digit())));
        }
        // Where 2.0 has always kept its data, and the names desktops know it by.
        assert_eq!(all[0].data_dir, home.path().join("share/VoiceFlow"));
        assert_eq!((all[0].app_id.as_str(), all[0].keyring()), ("io.github.infiniv.VoiceFlow", Some("VoiceFlow")));
        assert_eq!(all[0].v1_db(), Some(home.path().join(".VoiceFlow/VoiceFlow.db")));
        assert_eq!(all[1].v1_db(), None);
    }

    #[test]
    fn a_test_id_belongs_to_its_folder() {
        let id = |d: &str| Profile::resolve(false, Some(d.into()), Places::default()).app_id;
        assert_eq!(id("/tmp/vf-a"), id("/tmp/vf-a"), "stable for the client and the server");
        assert_ne!(id("/tmp/vf-a"), id("/tmp/vf-b"));
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn a_test_folder_may_not_overlap_real_data() {
        let home = tempfile::tempdir().unwrap();
        let share = home.path().join("share");
        std::fs::create_dir_all(share.join("VoiceFlow")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(share.join("VoiceFlow"), home.path().join("link")).unwrap();
        let refused = |release, d: &str| {
            Profile::resolve(release, Some(home.path().join(d)), places(home.path())).refusal().is_some()
        };
        for dir in ["share/VoiceFlow", "share/VoiceFlow/deep", "share", "share/new/../VoiceFlow", ".VoiceFlow", "."] {
            assert!(refused(false, dir), "{dir}");
        }
        #[cfg(unix)]
        assert!(refused(false, "link"));
        assert!(!refused(false, "share/VoiceFlow-dev") && !refused(false, "elsewhere"));
        // An installed VoiceFlow told to use its own folder is just itself.
        let same = Profile::resolve(true, Some(share.join("VoiceFlow")), places(home.path()));
        assert_eq!((same.kind, same.refusal()), (ProfileKind::Release, None));
        assert!(refused(true, "share"));
    }

    #[test]
    fn a_dev_build_sees_only_that_release_data_is_there() {
        let home = tempfile::tempdir().unwrap();
        let dev = Profile::resolve(false, None, places(home.path()));
        assert!(!dev.beside_release());
        std::fs::create_dir_all(home.path().join("share/VoiceFlow")).unwrap();
        assert!(dev.beside_release());
        assert!(!Profile::resolve(true, None, places(home.path())).beside_release());
        assert!(!Profile::resolve(false, Some("/tmp/x".into()), places(home.path())).beside_release());
    }

    #[test]
    fn only_files_inside_the_folder_are_deleted() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, out) = (tmp.path().join("data"), tmp.path().join("v1"));
        std::fs::create_dir_all(root.join("takes")).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        let theirs = out.join("a.wav");
        for f in [&theirs, &root.join("takes/a.wav"), &root.join("takes/b.wav")] {
            std::fs::write(f, "x").unwrap();
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&theirs, root.join("takes/link.wav")).unwrap();
            std::os::unix::fs::symlink(&out, root.join("folder")).unwrap();
        }
        for p in [&theirs, Path::new("../v1/a.wav"), Path::new("takes/link.wav"), Path::new("folder/a.wav")] {
            assert!(!remove_inside(&root, p).unwrap(), "{}", p.display());
        }
        for p in ["takes", "", ".", "takes/gone.wav"] {
            assert!(!remove_inside(&root, Path::new(p)).unwrap(), "{p}");
        }
        assert!(theirs.exists());
        assert_eq!(root.join("takes/link.wav").is_symlink(), cfg!(unix));
        assert!(remove_inside(&root, Path::new("takes/a.wav")).unwrap());
        assert!(remove_inside(&root, &root.join("takes/b.wav")).unwrap());
        assert!(!root.join("takes/a.wav").exists() && !root.join("takes/b.wav").exists());
    }
}
