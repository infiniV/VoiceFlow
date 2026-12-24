//! Which project the text goes to, from the processes behind a terminal window. Nothing on the screen is read.
//!
//! A terminal starts a shell on a pseudo terminal of its own, and the kernel knows which program is in front there:
//! the shell, an editor or a coding agent. Its working folder is in the project. One process may own several windows
//! and tabs, and nothing says which one the user looks at, so all of them must be in the same project.

use std::path::{Path, PathBuf};

/// A process, as `/proc/<pid>/stat` has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
    /// Its controlling terminal; 0 is none.
    pub tty: i32,
    /// The process group in front on that terminal.
    pub front: i32,
}

/// What [`decide`] may ask. The real one reads `/proc`, git and tmux; the tests make one up.
pub trait Facts {
    fn processes(&self) -> Vec<Process>;
    fn folder(&self, pid: u32) -> Option<PathBuf>;
    /// The git project a folder is in.
    fn project(&self, folder: &Path) -> Option<PathBuf>;
    /// For a tmux client on `tty`: the terminal of the pane it shows.
    fn tmux_pane(&self, client: u32, tty: i32) -> Option<i32>;
}

const TMUX: &str = "tmux: client";

/// What runs behind these is somewhere else: on another computer, in a container, or under a server that does not say
/// which of its panes is shown. The kernel cuts names to 15 characters.
const ELSEWHERE: &[&str] = &[
    "ssh",
    "sshpass",
    "autossh",
    "mosh-client",
    "et",
    "telnet",
    "docker",
    "podman",
    "kubectl",
    "distrobox",
    "toolbox",
    "machinectl",
    "screen",
    "zellij",
    "dtach",
    "abduco",
    "wezterm",
];

/// The one project behind the terminal window of `window`, or `None` when that is not certain.
pub fn decide(window: u32, facts: &impl Facts) -> Option<PathBuf> {
    let all = facts.processes();
    let mut project = None;
    for tty in terminals(window, &all) {
        let mut front = in_front(tty, &all)?;
        if front.name == TMUX {
            front = in_front(facts.tmux_pane(front.pid, tty)?, &all)?;
        }
        if front.name == TMUX || ELSEWHERE.contains(&front.name.as_str()) {
            return None;
        }
        let here = facts.project(&facts.folder(front.pid)?)?;
        if project.get_or_insert_with(|| here.clone()) != &here {
            return None;
        }
    }
    project
}

/// The terminals `window` opened: the first one on every way down from it. A terminal further down belongs to a program
/// that runs in it.
fn terminals(window: u32, all: &[Process]) -> Vec<i32> {
    // Its own is the one it was started from.
    let own = all.iter().find(|p| p.pid == window).map_or(0, |p| p.tty);
    let (mut out, mut look) = (Vec::new(), vec![window]);
    // Read one after the other, the entries may contradict each other; a ring of parents must still end.
    let mut left = all.len();
    while let Some(parent) = look.pop() {
        for p in all.iter().filter(|p| p.parent == parent && p.pid != parent) {
            if left == 0 {
                return Vec::new();
            }
            left -= 1;
            if p.tty == 0 || p.tty == own {
                look.push(p.pid);
            } else if !out.contains(&p.tty) {
                out.push(p.tty);
            }
        }
    }
    out
}

fn in_front(tty: i32, all: &[Process]) -> Option<&Process> {
    let group = all.iter().find(|p| p.tty == tty).and_then(|p| u32::try_from(p.front).ok())?;
    all.iter().find(|p| p.pid == group && p.tty == tty)
}

/// The project behind the terminal window of process `pid`.
#[cfg(target_os = "linux")]
pub fn project(pid: u32) -> Option<PathBuf> {
    decide(pid, &linux::Proc)
}

/// Windows and macOS: not built, so names are never used there.
#[cfg(not(target_os = "linux"))]
pub fn project(_pid: u32) -> Option<PathBuf> {
    None
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{Facts, Process};
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::Duration;

    const TMUX_TIME: Duration = Duration::from_millis(300);

    pub struct Proc;

    impl Facts for Proc {
        fn processes(&self) -> Vec<Process> {
            let Ok(dir) = std::fs::read_dir("/proc") else { return Vec::new() };
            dir.filter_map(|e| {
                let name = e.ok()?.file_name();
                name.to_str()?.parse::<u32>().ok()?;
                parse(&std::fs::read(Path::new("/proc").join(name).join("stat")).ok()?)
            })
            .collect()
        }

        fn folder(&self, pid: u32) -> Option<PathBuf> {
            std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
        }

        fn project(&self, folder: &Path) -> Option<PathBuf> {
            crate::list::root_of(folder, std::env::home_dir().as_deref())
        }

        fn tmux_pane(&self, client: u32, tty: i32) -> Option<i32> {
            let line = std::fs::read(format!("/proc/{client}/cmdline")).ok()?;
            let args: Vec<&str> = line.split(|b| *b == 0).filter_map(|a| std::str::from_utf8(a).ok()).collect();
            let mut tmux = Command::new("tmux");
            tmux.args(server(&args)).args(["list-clients", "-F", "#{client_tty} #{pane_tty}"]).env_remove("TMUX");
            let out = crate::list::output(tmux, TMUX_TIME, 64 << 10).ok()?;
            let ours = format!("/dev/pts/{}", minor(tty)?);
            let out = String::from_utf8(out).ok()?;
            let pane = out.lines().find_map(|l| l.split_once(' ').filter(|(c, _)| *c == ours))?.1;
            Some(device(pane.strip_prefix("/dev/pts/")?.parse().ok()?))
        }
    }

    /// The arguments that name the server a tmux client talks to.
    fn server<'a>(args: &[&'a str]) -> Vec<&'a str> {
        let at = args.iter().position(|a| a.starts_with("-S") || a.starts_with("-L"));
        match at {
            Some(i) if args[i].len() == 2 => args[i..].iter().take(2).copied().collect(),
            Some(i) => vec![args[i]],
            None => Vec::new(),
        }
    }

    /// The number of `/dev/pts/<n>` in the kernel's device number, and back.
    fn minor(tty: i32) -> Option<i32> {
        ((tty >> 8) & 0xfff == 136).then_some((tty & 0xff) | ((tty >> 12) & 0xfff00))
    }

    fn device(minor: i32) -> i32 {
        (minor & 0xff) | (136 << 8) | ((minor & 0xfff00) << 12)
    }

    fn parse(stat: &[u8]) -> Option<Process> {
        let stat = String::from_utf8_lossy(stat);
        // The name is in brackets and may hold brackets and spaces itself.
        let (pid, rest) = stat.split_once(" (")?;
        let (name, rest) = rest.rsplit_once(") ")?;
        let mut f = rest.split(' ').skip(1);
        let parent = f.next()?.parse().ok()?;
        let (tty, front) = (f.nth(2)?.parse().ok()?, f.next()?.parse().ok()?);
        Some(Process { pid: pid.parse().ok()?, parent, name: name.into(), tty, front })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn reads_a_stat_line() {
            let p = parse(b"2081825 (tmux: (client) S 2081809 2081820 2081825 34817 2081826 4194304 584 0").unwrap();
            let want =
                Process { pid: 2081825, parent: 2081809, name: "tmux: (client".into(), tty: 34817, front: 2081826 };
            assert_eq!(p, want);
            assert_eq!(parse(b"12 (cut"), None);
        }

        #[test]
        fn terminal_numbers_go_both_ways() {
            for n in [0, 1, 255, 256, 5000] {
                assert_eq!(minor(device(n)), Some(n));
            }
            assert_eq!(device(1), 34817);
            assert_eq!(minor(1025), None, "a console is not a pseudo terminal");
        }

        #[test]
        fn a_tmux_client_is_asked_about_its_own_server() {
            assert_eq!(server(&["tmux", "-S", "/tmp/s", "attach"]), ["-S", "/tmp/s"]);
            assert_eq!(server(&["tmux", "-Lwork"]), ["-Lwork"]);
            assert!(server(&["tmux", "attach"]).is_empty());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Made {
        all: Vec<Process>,
        folders: HashMap<u32, &'static str>,
        panes: HashMap<i32, i32>,
    }

    impl Made {
        /// `tty` 0 has nobody in front.
        fn add(mut self, pid: u32, parent: u32, name: &str, tty: i32, front: i32, folder: &'static str) -> Made {
            self.all.push(Process { pid, parent, name: name.into(), tty, front });
            self.folders.insert(pid, folder);
            self
        }
    }

    impl Facts for Made {
        fn processes(&self) -> Vec<Process> {
            self.all.clone()
        }
        fn folder(&self, pid: u32) -> Option<PathBuf> {
            self.folders.get(&pid).filter(|f| !f.is_empty()).map(PathBuf::from)
        }
        fn project(&self, folder: &Path) -> Option<PathBuf> {
            folder.ancestors().find(|f| f.parent() == Some(Path::new("/work"))).map(Path::to_path_buf)
        }
        fn tmux_pane(&self, _client: u32, tty: i32) -> Option<i32> {
            self.panes.get(&tty).copied()
        }
    }

    fn foot() -> Made {
        Made::default().add(1, 0, "init", 0, -1, "/").add(10, 1, "foot", 0, -1, "/home/me")
    }

    fn got(m: &Made) -> Option<String> {
        decide(10, m).map(|p| p.display().to_string())
    }

    #[test]
    fn the_program_in_front_decides() {
        let m = foot().add(11, 10, "bash", 5, 12, "/home/me").add(12, 11, "claude", 5, 12, "/work/tide/web");
        assert_eq!(got(&m).as_deref(), Some("/work/tide"));
        // The agent ends and the shell is in front again, outside any project.
        let m = foot().add(11, 10, "bash", 5, 11, "/home/me");
        assert_eq!(got(&m), None);
    }

    #[test]
    fn a_terminal_inside_the_terminal_does_not_count() {
        let m = foot().add(11, 10, "claude", 5, 11, "/work/tide").add(12, 11, "sh", 6, 12, "/work/other");
        assert_eq!(got(&m).as_deref(), Some("/work/tide"));
    }

    #[test]
    fn the_terminal_it_was_started_from_does_not_count() {
        let m = Made::default()
            .add(10, 9, "kitty", 3, 9, "/work/other")
            .add(20, 10, "kitten", 3, 9, "/work/other")
            .add(11, 10, "zsh", 5, 11, "/work/tide");
        assert_eq!(got(&m).as_deref(), Some("/work/tide"));
    }

    #[test]
    fn two_tabs_must_agree() {
        let same = foot().add(11, 10, "zsh", 5, 11, "/work/tide").add(12, 10, "zsh", 6, 12, "/work/tide/docs");
        assert_eq!(got(&same).as_deref(), Some("/work/tide"));
        let other = foot().add(11, 10, "zsh", 5, 11, "/work/tide").add(12, 10, "zsh", 6, 12, "/work/moon");
        assert_eq!(got(&other), None);
        let home = foot().add(11, 10, "zsh", 5, 11, "/work/tide").add(12, 10, "zsh", 6, 12, "/home/me");
        assert_eq!(got(&home), None);
    }

    #[test]
    fn tmux_is_asked_which_pane_shows() {
        let tmux = || {
            foot()
                .add(11, 10, "bash", 5, 12, "/home/me")
                .add(12, 11, "tmux: client", 5, 12, "/work/moon")
                .add(30, 1, "tmux: server", 0, -1, "/work/moon")
                .add(31, 30, "bash", 8, 31, "/work/moon")
                .add(32, 30, "codex", 9, 32, "/work/tide")
        };
        let mut m = tmux();
        assert_eq!(got(&m), None, "no answer from tmux");
        m.panes.insert(5, 9);
        assert_eq!(got(&m).as_deref(), Some("/work/tide"));
        let mut m = tmux().add(33, 30, "ssh", 10, 33, "/work/tide");
        m.panes.insert(5, 10);
        assert_eq!(got(&m), None);
    }

    #[test]
    fn nothing_when_it_cannot_be_known() {
        for name in ["ssh", "mosh-client", "docker", "screen", "zellij"] {
            assert_eq!(got(&foot().add(11, 10, name, 5, 11, "/work/tide")), None, "{name}");
        }
        assert_eq!(got(&foot()), None, "no terminal");
        assert_eq!(got(&foot().add(11, 10, "sudo", 5, 11, "")), None, "another user's folder");
        assert_eq!(got(&foot().add(11, 10, "bash", 5, 99, "/work/tide")), None, "the one in front is gone");
        assert_eq!(decide(77, &foot()), None, "the window is gone");
        let ring = Made::default().add(10, 11, "a", 0, -1, "/").add(11, 10, "b", 0, -1, "/");
        assert_eq!(got(&ring), None, "a ring of parents ends");
    }
}
