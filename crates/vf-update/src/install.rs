//! Putting a downloaded release in the place of the program that runs. Whatever fails, the old one stays where it was.

use crate::Fail;
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use vf_core::{clear_inside, remove_inside};

/// How this copy was installed, so how it can be replaced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Install {
    /// The file the user starts.
    AppImage(PathBuf),
    /// The `.app` folder.
    MacApp(PathBuf),
    /// The installer replaces it.
    Windows,
    /// A deb, an rpm, or a place this user can't write to.
    ByHand,
}

/// What the app does once the new version is in place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    Restart,
    /// The installer that was started waits for that, and starts the new version if it was told to.
    Quit,
}

impl Install {
    /// `exe`: the running program. `env`: the environment.
    pub fn detect(exe: &Path, env: impl Fn(&str) -> Option<OsString>) -> Install {
        match std::env::consts::OS {
            "linux" => appimage(exe, env),
            "macos" => mac_app(exe),
            "windows" if exe.with_file_name("uninstall.exe").is_file() => Install::Windows,
            _ => Install::ByHand,
        }
    }

    /// The end of its name in a release, and of the downloaded file. `None` when there is nothing to download.
    pub(crate) fn package(&self) -> Option<(&'static str, &'static str)> {
        match self {
            Install::AppImage(_) => Some(("appimage", "AppImage")),
            Install::MacApp(_) => Some(("app", "app.tar.gz")),
            Install::Windows => Some(("nsis", "exe")),
            Install::ByHand => None,
        }
    }

    /// Replaces the program with `file`, which has to have this SHA-256. `restart`: the user waits for the new one.
    pub(crate) fn replace(&self, file: &Path, sha256: &str, restart: bool) -> Result<After, Fail> {
        match self {
            Install::AppImage(program) => swap_file(file, sha256, program).map(|()| After::Restart),
            Install::MacApp(app) => {
                check(file, sha256)?;
                swap_app(file, app).map(|()| After::Restart)
            }
            Install::Windows => {
                check(file, sha256)?;
                let mut setup = Command::new(file);
                setup.args(["/S", "/UPDATE"]).args(restart.then_some("/R"));
                setup.spawn().map_err(|e| Fail::Install(e.to_string()))?;
                Ok(After::Quit)
            }
            Install::ByHand => Err(Fail::NothingReady),
        }
    }
}

/// A program that an AppImage starts inherits `APPIMAGE`, so it counts only when we run from inside that one.
fn appimage(exe: &Path, env: impl Fn(&str) -> Option<OsString>) -> Install {
    let real = |name: &str| env(name).and_then(|p| Path::new(&p).canonicalize().ok());
    let (Some(file), Some(mounted), Ok(exe)) = (real("APPIMAGE"), real("APPDIR"), exe.canonicalize()) else {
        return Install::ByHand;
    };
    let ours = file.is_file() && exe.starts_with(mounted) && file.parent().is_some_and(writable);
    if ours { Install::AppImage(file) } else { Install::ByHand }
}

fn mac_app(exe: &Path) -> Install {
    // VoiceFlow.app/Contents/MacOS/voiceflow
    let app = exe.ancestors().nth(3).filter(|a| a.extension().is_some_and(|e| e == "app"));
    match app {
        Some(app) if app.parent().is_some_and(writable) => Install::MacApp(app.into()),
        _ => Install::ByHand,
    }
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".voiceflow-{}", std::process::id()));
    std::fs::write(&probe, "").and_then(|()| remove_inside(dir, &probe)).is_ok()
}

fn hex(hash: Sha256) -> String {
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Fails with [`Fail::Damaged`] unless `file` has this SHA-256. With `to`, writes what it read there as it goes.
fn copy_checked(file: &Path, sha256: &str, mut to: Option<&mut std::fs::File>) -> Result<(), Fail> {
    let mut from = std::fs::File::open(file)?;
    let (mut hash, mut buf) = (Sha256::new(), vec![0u8; 1 << 20]);
    loop {
        let n = from.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        if let Some(to) = &mut to {
            to.write_all(&buf[..n])?;
        }
    }
    if hex(hash) == sha256 { Ok(()) } else { Err(Fail::Damaged) }
}

pub(crate) fn check(file: &Path, sha256: &str) -> Result<(), Fail> {
    copy_checked(file, sha256, None)
}

/// `.VoiceFlow.AppImage.new`
fn beside(path: &Path, end: &str) -> Option<(PathBuf, String)> {
    let name = path.file_name()?.to_str()?;
    Some((path.parent()?.into(), format!(".{name}.{end}")))
}

/// The new file is written whole beside the old one, then takes its name in one step. The running program keeps the
/// old file until it ends.
fn swap_file(new: &Path, sha256: &str, program: &Path) -> Result<(), Fail> {
    let rights = std::fs::metadata(program)?.permissions();
    let (dir, name) = beside(program, "new").ok_or_else(|| Fail::Install("its name is not text".into()))?;
    let tmp = dir.join(name);
    let put = || {
        remove_inside(&dir, &tmp)?;
        let mut to = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        copy_checked(new, sha256, Some(&mut to))?;
        to.set_permissions(rights)?;
        to.sync_all()?;
        drop(to);
        Ok(std::fs::rename(&tmp, program)?)
    };
    let done: Result<(), Fail> = put();
    if done.is_err() {
        let _ = remove_inside(&dir, &tmp);
    }
    done
}

/// Unpacks the new app beside the old one, moves the old one away and the new one into its place.
fn swap_app(archive: &Path, app: &Path) -> Result<(), Fail> {
    let odd = || Fail::Install("the app's folder has an odd name".into());
    let (dir, new) = beside(app, "new").ok_or_else(odd)?;
    let (_, old) = beside(app, "old").ok_or_else(odd)?;
    let (unpacked, aside) = (dir.join(&new), dir.join(&old));
    let put = || {
        clear_inside(&dir, &new)?;
        clear_inside(&dir, &old)?;
        std::fs::create_dir(&unpacked)?;
        let said = Command::new("tar").arg("-xzf").arg(archive).arg("-C").arg(&unpacked).output()?;
        if !said.status.success() {
            return Err(Fail::Install("it could not be unpacked".into()));
        }
        let fresh = unpacked.join("VoiceFlow.app");
        if !fresh.join("Contents/MacOS").is_dir() {
            return Err(Fail::Install("there is no app in the download".into()));
        }
        std::fs::rename(app, &aside)?;
        std::fs::rename(&fresh, app).inspect_err(|_| {
            if let Err(e) = std::fs::rename(&aside, app) {
                log::error!("the old app is in {} and could not be moved back: {e}", aside.display());
            }
        })?;
        clear_inside(&dir, &old)?;
        Ok(())
    };
    let done = put();
    let _ = clear_inside(&dir, &new);
    // Clearing away the old one may fail; the new one is in place all the same.
    if done.is_err() && !unpacked.exists() && aside.exists() && app.exists() { Ok(()) } else { done }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[cfg(unix)]
    #[test]
    fn only_the_appimage_we_run_from_is_ours() {
        let tmp = tempfile::tempdir().unwrap();
        let at = |p: &str| tmp.path().join(p);
        for dir in ["mount/usr/bin", "other", "apps"] {
            std::fs::create_dir_all(at(dir)).unwrap();
        }
        for file in ["mount/usr/bin/voiceflow", "apps/VoiceFlow.AppImage", "other/voiceflow"] {
            std::fs::write(at(file), "x").unwrap();
        }
        std::os::unix::fs::symlink(at("apps/VoiceFlow.AppImage"), at("link")).unwrap();
        let detect = |exe: &str, vars: &[(&str, &str)]| {
            let vars: HashMap<&str, OsString> = vars.iter().map(|(k, v)| (*k, at(v).into())).collect();
            appimage(&at(exe), |name| vars.get(name).cloned())
        };
        let real = at("apps/VoiceFlow.AppImage").canonicalize().unwrap();
        let both = [("APPIMAGE", "link"), ("APPDIR", "mount")];
        // The file behind a link is replaced, not the link.
        assert_eq!(detect("mount/usr/bin/voiceflow", &both), Install::AppImage(real));
        // Started from a terminal that is an AppImage itself.
        assert_eq!(detect("other/voiceflow", &both), Install::ByHand);
        assert_eq!(detect("mount/usr/bin/voiceflow", &both[..1]), Install::ByHand);
        assert_eq!(detect("mount/usr/bin/voiceflow", &[]), Install::ByHand);
        assert_eq!(detect("mount/usr/bin/voiceflow", &[("APPIMAGE", "gone"), both[1]]), Install::ByHand);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_disk_that_gets_full_during_the_swap_leaves_the_old_program() {
        let tmp = tempfile::tempdir().unwrap();
        let new = tmp.path().join("new");
        std::fs::write(&new, "new").unwrap();
        let mut full = OpenOptions::new().write(true).open("/dev/full").unwrap();
        assert!(matches!(copy_checked(&new, "", Some(&mut full)), Err(Fail::NoRoom)));
        // A file in the way stands for any other failure half way.
        let program = tmp.path().join("app");
        std::fs::write(&program, "old").unwrap();
        std::fs::create_dir(tmp.path().join(".app.new")).unwrap();
        assert!(swap_file(&new, &hex(Sha256::new_with_prefix("new")), &program).is_err());
        assert_eq!(std::fs::read(&program).unwrap(), b"old");
    }

    /// The macOS way, which needs only `tar`. What macOS thinks of the result is not tested here.
    #[cfg(unix)]
    #[test]
    fn an_app_folder_is_swapped_whole_or_not_at_all() {
        let tmp = tempfile::tempdir().unwrap();
        let make = |root: &Path, text: &str| {
            std::fs::create_dir_all(root.join("VoiceFlow.app/Contents/MacOS")).unwrap();
            std::fs::write(root.join("VoiceFlow.app/Contents/MacOS/voiceflow"), text).unwrap();
        };
        let (apps, next) = (tmp.path().join("Applications"), tmp.path().join("next"));
        make(&apps, "old");
        make(&next, "new");
        std::fs::write(apps.join("Mail.app"), "somebody else's").unwrap();
        let archive = tmp.path().join("new.tar.gz");
        let tar = |what: &str| {
            let ok = Command::new("tar").arg("-C").arg(&next).arg("-czf").arg(&archive).arg(what).status().unwrap();
            assert!(ok.success());
        };
        let app = apps.join("VoiceFlow.app");
        let runs = || std::fs::read_to_string(app.join("Contents/MacOS/voiceflow")).unwrap();
        let names = || std::fs::read_dir(&apps).unwrap().count();
        std::fs::write(&archive, "no archive").unwrap();
        assert!(swap_app(&archive, &app).is_err());
        std::fs::create_dir(next.join("Other.app")).unwrap();
        tar("Other.app");
        assert!(swap_app(&archive, &app).is_err());
        assert_eq!((runs().as_str(), names()), ("old", 2));
        tar("VoiceFlow.app");
        swap_app(&archive, &app).unwrap();
        assert_eq!((runs().as_str(), names()), ("new", 2));
        assert_eq!(mac_app(&app.join("Contents/MacOS/voiceflow")), Install::MacApp(app.clone()));
        assert_eq!(mac_app(Path::new("/usr/local/bin/voiceflow")), Install::ByHand);
    }
}
