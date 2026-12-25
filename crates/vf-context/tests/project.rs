//! Real git, real processes and real pseudo terminals, in folders the test makes. Nothing outside them is listed.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;
#[cfg(target_os = "linux")]
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};
use vf_context::list::{self, Skip};
use vf_context::{Names, Projects};

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(["-c", "init.defaultBranch=main", "-C"])
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

fn write(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, "x").unwrap();
}

/// The fixture as a git project, half of it added and half of it new.
fn orrery(dir: &Path) -> PathBuf {
    let root = dir.join("orrery");
    let files: Vec<&str> = include_str!("data/files.txt").lines().collect();
    let (old, new) = files.split_at(files.len() / 2);
    old.iter().for_each(|f| write(&root.join(f)));
    git(&root, &["init", "-q"]);
    git(&root, &["add", "-A"]);
    new.iter().for_each(|f| write(&root.join(f)));
    std::fs::write(root.join(".gitignore"), "build/\n*.log\n").unwrap();
    for f in ["build/settingsFields.js", "relay.log", ".env", "web/.env.local", "infra/id_rsa"] {
        write(&root.join(f));
    }
    root
}

const TIME: Duration = Duration::from_secs(20);

#[test]
fn lists_tracked_and_new_files_but_no_ignored_hidden_or_secret_ones() {
    let tmp = tempfile::tempdir().unwrap();
    let root = orrery(tmp.path());
    let mut got = list::files(&root, TIME).unwrap();
    got.sort();
    let mut want: Vec<&str> = include_str!("data/files.txt").lines().collect();
    want.retain(|p| !p.starts_with('.') && !p.ends_with(".pem"));
    want.sort_unstable();
    assert!(want.len() >= 300);
    assert_eq!(got, want);
}

#[test]
fn a_missing_broken_or_looped_project_does_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(list::files(&tmp.path().join("gone"), TIME), Err(Skip::NoGit));
    let broken = tmp.path().join("broken");
    write(&broken.join(".git"));
    assert_eq!(list::files(&broken, TIME), Err(Skip::NoGit));
    let root = orrery(tmp.path());
    let before = list::files(&root, TIME).unwrap().len();
    std::os::unix::fs::symlink(&root, root.join("web/loop")).unwrap();
    std::os::unix::fs::symlink("round", root.join("round")).unwrap();
    let after = list::files(&root, TIME).unwrap();
    // A link is a name of its own, and nothing behind it is read.
    assert!(after.len() <= before + 2 && !after.iter().any(|f| f.starts_with("web/loop/")), "{}", after.len());
}

/// A project's own config must not be able to start a program.
#[test]
fn listing_runs_nothing_the_project_names() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let root = orrery(tmp.path());
    let (hook, trace) = (tmp.path().join("hook.sh"), tmp.path().join("ran"));
    std::fs::write(&hook, format!("#!/bin/sh\ntouch {}\n", trace.display())).unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    git(&root, &["config", "core.fsmonitor", hook.to_str().unwrap()]);
    list::files(&root, TIME).unwrap();
    assert!(!trace.exists());
}

#[cfg(target_os = "linux")]
/// Stops the process it holds when the test ends, also when it fails.
struct Running(Child);

#[cfg(target_os = "linux")]
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// `script` stands in for a terminal: it opens a pseudo terminal and runs `command` on it.
#[cfg(target_os = "linux")]
fn terminal(dir: &Path, command: &str) -> Running {
    let child = Command::new("script")
        .args(["-qfc", command, "/dev/null"])
        .current_dir(dir)
        .env("TERM", "xterm")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("script, from util-linux");
    Running(child)
}

#[cfg(target_os = "linux")]
fn soon<T>(what: &str, mut get: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(t) = get() {
            return t;
        }
        assert!(start.elapsed() < TIME, "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_terminal_in_a_project_gives_its_names_and_new_files_are_seen() {
    let tmp = tempfile::tempdir().unwrap();
    let root = orrery(tmp.path());
    let term = terminal(&root.join("web/src"), "exec sleep 60");
    let pid = Some(term.0.id());
    soon("the project is found", || vf_context::window::project(term.0.id()).filter(|p| *p == root));

    let projects = Projects::default();
    let found = projects.find(pid);
    let names = soon("its names are read", || found.now());
    assert_eq!(names.apply("Open settings fields dot ts.", &[]).0, "Open settingsFields.ts.");
    assert_eq!(names.apply("Open comet tail dot ts.", &[]).1, 0);

    write(&root.join("web/src/cometTail.ts"));
    soon("the new file is seen", || {
        // As every take does. One lookup alone may come before this has the lock, and then keeps the names it knows.
        projects.warm(pid);
        let names = projects.find(pid);
        let names = soon("names", || names.now());
        (names.apply("Open comet tail dot ts.", &[]).0 == "Open cometTail.ts.").then_some(())
    });
}

#[cfg(target_os = "linux")]
#[test]
fn a_terminal_outside_a_project_gives_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let term = terminal(tmp.path(), "exec sleep 60");
    let projects = Projects::default();
    std::thread::sleep(Duration::from_millis(300));
    let found = projects.find(Some(term.0.id()));
    std::thread::sleep(Duration::from_millis(300));
    assert!(found.now().is_none());
    assert!(projects.find(None).now().is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn a_real_tmux_says_which_pane_shows() {
    if Command::new("tmux").arg("-V").output().is_err() {
        println!("skipped: no tmux here");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = orrery(tmp.path());
    let socket = tmp.path().join("s");
    let tmux = |args: &[&str]| {
        let done = Command::new("tmux").arg("-S").arg(&socket).args(["-f", "/dev/null"]).args(args).status().unwrap();
        assert!(done.success(), "tmux {args:?}");
    };
    // The client starts elsewhere; the second window, which shows, is in the project.
    tmux(&["new-session", "-d", "-s", "a", "-c", "/", "sleep 60"]);
    tmux(&["new-window", "-t", "a", "-c", root.to_str().unwrap(), "sleep 60"]);
    let term = terminal(tmp.path(), &format!("exec tmux -S {} attach -t a", socket.display()));
    let seen = || vf_context::window::project(term.0.id());
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        soon("the pane's project", || seen().filter(|p| *p == root));
        tmux(&["select-window", "-t", "a:0"]);
        soon("the other window has none", || seen().is_none().then_some(()));
    }));
    tmux(&["kill-server"]);
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

/// Every lookup returns at once, whatever the project is like. What is not ready is simply not there.
#[test]
fn asking_never_waits() {
    let projects = Projects::default();
    let t = Instant::now();
    for pid in [None, Some(std::process::id()), Some(u32::MAX)] {
        projects.warm(pid);
        let _ = projects.find(pid).now();
    }
    assert!(t.elapsed() < Duration::from_millis(100), "{:?}", t.elapsed());
}

/// Prints what a project of 50,000 files costs. Over the budget it must be skipped, not waited for.
#[test]
fn a_huge_project_is_read_or_skipped_within_the_budget() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("huge");
    for d in 0..500 {
        let dir = root.join(format!("pkg{d}"));
        std::fs::create_dir_all(&dir).unwrap();
        (0..100).for_each(|f| std::fs::write(dir.join(format!("tideChart{d}x{f}.ts")), "").unwrap());
    }
    git(&root, &["init", "-q"]);
    git(&root, &["add", "-A"]);
    let t = Instant::now();
    let files = list::files(&root, list::TIME);
    let took = t.elapsed();
    println!(
        "50,000 files: listed in {took:?}, {}",
        files.as_ref().map_or_else(|s| s.to_string(), |f| f.len().to_string())
    );
    assert!(took < list::TIME + Duration::from_millis(500), "{took:?}");
    if let Ok(files) = files {
        let t = Instant::now();
        let names = Names::new(files);
        println!("index of {}: {:?}", names.len(), t.elapsed());
    }
    write(&root.join("one/more.ts"));
    assert_eq!(list::files(&root, TIME), Err(Skip::TooBig));
}
