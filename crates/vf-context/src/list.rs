//! The files of a project, as git sees them: tracked ones, and new ones that are not ignored.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// Listing takes a few milliseconds for a usual project. One that needs longer than this is skipped.
pub const TIME: Duration = Duration::from_millis(1500);
/// A project with more files is skipped.
pub const MOST_FILES: usize = 50_000;
const MOST_BYTES: u64 = 8 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skip {
    TooSlow,
    TooBig,
    /// Git is missing, or it refused.
    NoGit,
}

impl std::fmt::Display for Skip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Skip::TooSlow => "listing it takes too long",
            Skip::TooBig => "it has too many files",
            Skip::NoGit => "git could not list it",
        })
    }
}

/// The git project `dir` is in. The home folder and the root of the disk are not projects, even with a `.git`.
pub fn root_of(dir: &Path, home: Option<&Path>) -> Option<PathBuf> {
    let root = dir.ancestors().find(|d| d.join(".git").exists())?;
    (root.parent().is_some() && Some(root) != home).then(|| root.to_path_buf())
}

/// The files under `root`, relative to it, without hidden and secret ones. Takes at most `time`.
pub fn files(root: &Path, time: Duration) -> Result<Vec<String>, Skip> {
    listed(git(root), time)
}

fn git(root: &Path) -> Command {
    let mut c = Command::new("git");
    // A project's own config may name a program for git to run.
    c.args(["-c", "core.fsmonitor=false", "-C"]).arg(root);
    c.args(["ls-files", "-z", "--cached", "--others", "--exclude-standard", "--deduplicate"]);
    c.env("GIT_OPTIONAL_LOCKS", "0");
    for var in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_CEILING_DIRECTORIES"] {
        c.env_remove(var);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

fn listed(command: Command, time: Duration) -> Result<Vec<String>, Skip> {
    let out = output(command, time, MOST_BYTES)?;
    let mut files = Vec::new();
    for path in out.split(|b| *b == 0).filter_map(|p| std::str::from_utf8(p).ok()).filter(|p| offered(p)) {
        if files.len() == MOST_FILES {
            return Err(Skip::TooBig);
        }
        files.push(path.to_string());
    }
    Ok(files)
}

/// What `command` prints, if it ends well within `time` and prints at most `most` bytes. Never waits longer, also when
/// the process cannot be killed.
pub(crate) fn output(mut command: Command, time: Duration, most: u64) -> Result<Vec<u8>, Skip> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = command.spawn().map_err(|_| Skip::NoGit)?;
    let Some(stdout) = child.stdout.take() else { return Err(Skip::NoGit) };
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut out = Vec::new();
        let read = stdout.take(most + 1).read_to_end(&mut out);
        let _ = tx.send(read.map(|_| out));
    });
    let result = match rx.recv_timeout(time) {
        Ok(Ok(out)) if out.len() as u64 > most => Err(Skip::TooBig),
        Ok(Ok(out)) => Ok(out),
        Ok(Err(_)) => Err(Skip::NoGit),
        Err(_) => Err(Skip::TooSlow),
    };
    if result.is_err() {
        let _ = child.kill();
        // Reaped in the background: a process stuck in the kernel dies only when its disk answers.
        std::thread::spawn(move || child.wait());
        return result;
    }
    // The pipe is closed, so the process is done or about to be.
    match child.wait() {
        Ok(status) if status.success() => result,
        _ => Err(Skip::NoGit),
    }
}

const SECRET: &[&str] =
    &["pem", "key", "p12", "pfx", "jks", "keystore", "kdbx", "asc", "gpg", "ovpn", "mobileprovision"];
const SECRET_NAMES: &[&str] = &["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519", "htpasswd", "netrc"];

/// Hidden files and folders, key files, and names with characters that do not belong in a prompt are left out. A name
/// ends up in a terminal, and whoever wrote the project chose it.
fn offered(path: &str) -> bool {
    let hidden = path.split('/').any(|part| part.is_empty() || part.starts_with('.'));
    let plain = |c: char| c.is_alphanumeric() || "-_.+@[]()/".contains(c);
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    !hidden && path.len() <= 400 && path.chars().all(plain) && !SECRET.contains(&ext) && !SECRET_NAMES.contains(&&*name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn hidden_secret_and_strange_names_are_not_offered() {
        for p in ["src/main.rs", "app/[slug]/page.tsx", "docs/Über.md", "Dockerfile", "web/env.ts"] {
            assert!(offered(p), "{p}");
        }
        for p in [
            ".env",
            "web/.env.local",
            ".github/workflows/ci.yml",
            "infra/secrets.pem",
            "deploy/id_rsa",
            "a\u{1b}[2J.ts",
            "a\nb.ts",
            "a;b.ts",
            "$(x).ts",
            "",
        ] {
            assert!(!offered(p), "{p:?}");
        }
    }

    #[test]
    fn the_root_is_the_nearest_git_folder_but_never_home() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let deep = home.join("work/orrery/web/src");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::create_dir_all(home.join(".git")).unwrap();
        assert_eq!(root_of(&deep, Some(home)), None, "a home folder kept in git is not a project");
        std::fs::create_dir_all(home.join("work/orrery/.git")).unwrap();
        assert_eq!(root_of(&deep, Some(home)), Some(home.join("work/orrery")));
        // A git worktree has a file there.
        std::fs::write(home.join("work/orrery/web/.git"), "gitdir: elsewhere").unwrap();
        assert_eq!(root_of(&deep, Some(home)), Some(home.join("work/orrery/web")));
    }

    #[cfg(unix)]
    #[test]
    fn a_command_that_hangs_or_floods_is_cut_off() {
        let sh = |script: &str| {
            let mut c = Command::new("sh");
            c.args(["-c", script]);
            c
        };
        let t = Instant::now();
        assert_eq!(output(sh("exec sleep 20"), Duration::from_millis(200), 100), Err(Skip::TooSlow));
        assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
        assert_eq!(output(sh("exec yes"), Duration::from_secs(10), 1000), Err(Skip::TooBig));
        assert_eq!(output(sh("echo a; exit 3"), Duration::from_secs(10), 1000), Err(Skip::NoGit));
        assert_eq!(output(sh("printf ab"), Duration::from_secs(10), 1000), Ok(b"ab".to_vec()));
        assert_eq!(output(Command::new("no-such-git"), Duration::from_secs(1), 1000), Err(Skip::NoGit));
        let many = format!("yes a.ts | head -n {} | tr '\\n' '\\0'", MOST_FILES + 1);
        assert_eq!(listed(sh(&many), Duration::from_secs(20)), Err(Skip::TooBig));
    }
}
