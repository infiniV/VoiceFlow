//! 100 spoken prompts and 180 ordinary sentences against a project of 357 files. `cargo test -p vf-context --test names
//! -- --nocapture` prints the scores and every miss.

#[path = "../../vf-text/tests/common/sentences.rs"]
mod sentences;

use std::time::{Duration, Instant};
use vf_context::Names;

const FILES: &str = include_str!("data/files.txt");
const TUNE: &str = include_str!("data/prompts-tune.txt");
const HELD: &str = include_str!("data/prompts-held.txt");
const ORDINARY: &str = include_str!("data/ordinary.txt");

fn paths() -> Vec<String> {
    // What `list` leaves out. tests/project.rs checks that it does.
    FILES.lines().filter(|p| !p.starts_with('.') && !p.ends_with(".pem")).map(str::to_string).collect()
}

fn fixture() -> Names {
    Names::new(paths())
}

fn lines(data: &str) -> impl Iterator<Item = &str> {
    data.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty())
}

/// `{said|wanted}` pieces and the plain text around them.
enum Piece<'a> {
    Plain(&'a str),
    Name { said: &'a str, want: &'a str },
}

fn pieces(line: &str) -> Vec<Piece<'_>> {
    line.split('{')
        .flat_map(|part| match part.split_once('}') {
            Some((name, rest)) => {
                let (said, want) = name.split_once('|').expect("said|wanted");
                vec![Piece::Name { said, want }, Piece::Plain(rest)]
            }
            None => vec![Piece::Plain(part)],
        })
        .collect()
}

#[derive(Default)]
struct Score {
    names: usize,
    right: usize,
    misses: Vec<String>,
    /// Prompts with something written that is not the name that was meant.
    wrong: Vec<String>,
}

fn score(names: &Names, data: &str) -> Score {
    let mut s = Score::default();
    for line in lines(data) {
        let pieces = pieces(line);
        let count = pieces.iter().filter(|p| matches!(p, Piece::Name { .. })).count();
        // Bit n set: name n was written.
        let text = |written: u32| -> String {
            let mut n = 0;
            pieces
                .iter()
                .map(|p| match p {
                    Piece::Plain(t) => *t,
                    Piece::Name { said, want } => {
                        n += 1;
                        if written >> (n - 1) & 1 == 1 { want } else { said }
                    }
                })
                .collect()
        };
        let got = names.apply(&text(0), &[]).0;
        s.names += count;
        // All of them first: a name may already be said the way it is written.
        match (0..1u32 << count).rev().find(|w| text(*w) == got) {
            Some(written) => {
                s.right += written.count_ones() as usize;
                if written.count_ones() as usize != count {
                    s.misses.push(got);
                }
            }
            None => s.wrong.push(format!("{} -> {got}", text(0))),
        }
    }
    s
}

/// Prints the score and every miss, then holds it to the bar of BUILD.md.
#[allow(clippy::print_stdout, reason = "the score and the misses are what this test is read for")]
fn nine_in_ten(set: &str, data: &str, prompts: usize) {
    let s = score(&fixture(), data);
    println!("{set}: {} of {} names right, {} wrong", s.right, s.names, s.wrong.len());
    s.misses.iter().for_each(|m| println!("  missed: {m}"));
    s.wrong.iter().for_each(|w| println!("  WRONG: {w}"));
    assert_eq!(lines(data).count(), prompts);
    assert!(s.wrong.is_empty());
    assert!(s.right * 10 >= s.names * 9, "{} of {}", s.right, s.names);
}

#[test]
fn nine_in_ten_of_the_tuning_prompts() {
    nine_in_ten("tuning", TUNE, 60);
}

#[test]
fn nine_in_ten_of_the_held_out_prompts() {
    nine_in_ten("held out", HELD, 40);
}

#[test]
fn ordinary_sentences_stay_as_they_are() {
    let names = fixture();
    let all: Vec<&str> = lines(ORDINARY).chain(sentences::SENTENCES.iter().flat_map(|(a, b)| [*a, *b])).collect();
    // This one does mean a file, and the fixture has it.
    let meant = "Run it on src slash main dot rs with dash dash verbose.";
    let changed: Vec<String> = all
        .iter()
        .filter(|s| **s != meant)
        .filter_map(|s| Some(names.apply(s, &[]).0).filter(|got| got != s).map(|got| format!("{s} -> {got}")))
        .collect();
    println!("{} ordinary sentences, {} changed", all.len(), changed.len());
    assert!(lines(ORDINARY).count() >= 150);
    assert!(changed.is_empty(), "{}", changed.join("\n"));
    assert_eq!(names.apply(meant, &[]).0, "Run it on src/main.rs with dash dash verbose.");
    // All of it as one long dictation.
    let long = lines(ORDINARY).collect::<Vec<_>>().join(" ");
    assert_eq!(names.apply(&long, &[]), (long.clone(), 0));
}

#[track_caller]
fn check(files: &[&str], rows: &[(&str, &str)]) {
    let names = Names::new(files.iter().map(|f| f.to_string()).collect());
    let bad: Vec<String> = rows
        .iter()
        .filter_map(|(said, want)| {
            let got = names.apply(said, &[]).0;
            (got != *want).then(|| format!("{said:?}\n  got  {got:?}\n  want {want:?}"))
        })
        .collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn two_names_that_fit_leave_the_text_alone() {
    check(
        &["a/userService.ts", "a/user-service.ts", "Button.tsx", "button.tsx", "x/index.ts", "y/index.ts"],
        &[
            ("See user service dot ts.", "See user service dot ts."),
            ("See user dash service dot ts.", "See user-service.ts."),
            ("See button dot tsx.", "See button dot tsx."),
            ("See index dot ts.", "See index.ts."),
            ("See x slash index dot ts.", "See x/index.ts."),
            ("See z slash index dot ts.", "See z slash index dot ts."),
        ],
    );
}

#[test]
fn an_order_is_not_part_of_the_name() {
    check(
        &["user.ts", "updateUser.ts", "openMain.rs", "useAuth.ts", "settings.ts"],
        &[
            ("Update user dot ts and commit.", "Update user dot ts and commit."),
            ("Please open main dot rs.", "Please open main dot rs."),
            ("Look at update user dot ts.", "Look at updateUser.ts."),
            ("Update user dot ts returns nothing.", "updateUser.ts returns nothing."),
            ("Fix use auth dot ts.", "Fix useAuth.ts."),
            ("Open user dot ts.", "Open user.ts."),
            ("Open user settings dot ts.", "Open user settings dot ts."),
            ("Create user update user dot ts.", "Create user update user dot ts."),
            ("Create a file called side update user dot ts.", "Create a file called side update user dot ts."),
        ],
    );
}

#[test]
fn a_misheard_name_needs_a_long_name_and_no_neighbour() {
    check(
        &["hyprland_config.rs", "stations.ts", "station.ts", "step2_parser.py", "auth.go", "sync.rs", "lagoonCard.tsx"],
        &[
            ("Open hype land config dot rs.", "Open hyprland_config.rs."),
            ("Open sink dot rs.", "Open sync.rs."),
            ("Create a new sink dot rs.", "Create a new sink dot rs."),
            ("Create hype land config dot rs.", "Create hype land config dot rs."),
            ("Open statian dot ts.", "Open statian dot ts."),
            ("Open step three parser dot py.", "Open step three parser dot py."),
            ("Open auto dot go.", "Open auto dot go."),
            ("Open dragoon card dot tsx.", "Open dragoon card dot tsx."),
        ],
    );
}

#[test]
fn code_links_and_products_are_left_alone() {
    let same = |s: &'static str| (s, s);
    check(
        &[
            "node.js",
            "src/main.rs",
            "app/[slug]/page.tsx",
            "Dockerfile",
            "README.md",
            "docs/README.md",
            "config.go",
            "LICENSE",
            "meeting-notes/a.md",
        ],
        &[
            same("We run Node.js here."),
            same("Run `cat main dot rs` first."),
            same("See https://example.com/src/Main.rs now."),
            same("Mail me@main.rs about it."),
            same("Look at /srv/main.rs on the server."),
            same("Look at src/main.rs, please."),
            same("Update the readme please."),
            same("Write a readme file."),
            same("Open the config file."),
            same("Open the license file."),
            same("Take the meeting notes folder names."),
            ("Open src/Main.rs, please.", "Open src/main.rs, please."),
            ("Update the readme file.", "Update the README.md."),
            ("Edit the docker file.", "Edit the Dockerfile."),
            ("Look in the meeting notes folder.", "Look in the meeting-notes folder."),
            ("(see main dot rs)", "(see main.rs)"),
            ("What is main dot rs's job?", "What is main.rs's job?"),
        ],
    );
}

#[test]
fn the_users_own_words_win() {
    let names = Names::new(vec!["src/kubernetesClient.ts".into(), "src/main.rs".into(), "src/sync.rs".into()]);
    let one = |text: &str, keep: &[&str]| names.apply(text, keep).0;
    assert_eq!(one("See Main dot rs.", &["Main dot rs"]), "See Main dot rs.", "a snippet that wrote this itself");
    assert_eq!(
        one("Always: read Main dot rs first.", &["always: read Main dot rs first"]),
        "Always: read Main dot rs first."
    );
    assert_eq!(one("See Kubernetes client dot ts.", &["Kubernetes"]), "See kubernetesClient.ts.");
    assert_eq!(one("See sink dot rs.", &["sink"]), "See sink dot rs.", "a guess never takes one in");
}

/// The limit for the text of a take: 200 words, 50,000 names.
const LIMIT: Duration = Duration::from_millis(if cfg!(debug_assertions) { 250 } else { 25 });

#[test]
fn a_long_dictation_and_a_huge_project_stay_under_the_limit() {
    let (a, b) = (["user", "tide", "moon", "star", "test"], ["Service", "Chart", "Panel", "Table", "Handler"]);
    let files: Vec<String> =
        (0..50_000).map(|i| format!("pkg{}/src/{}{}{}.ts", i % 97, a[i % 5], b[i / 5 % 5], i / 25)).collect();
    let t = Instant::now();
    let names = Names::new(files);
    println!("index of 50,000 names: {} ms", t.elapsed().as_millis());
    // Half of them exist, the rest are misheard, which costs most.
    let text = (0..25)
        .map(|i| format!("Look at the user service {} dot ts and tide chert {} dot ts", i * 2, i))
        .collect::<Vec<_>>()
        .join(". ");
    assert!(text.split(' ').count() >= 200);
    let mut worst = Duration::ZERO;
    for _ in 0..5 {
        let t = Instant::now();
        names.apply(&text, &[]);
        worst = worst.max(t.elapsed());
    }
    println!("{} words against 50,000 names: {worst:?}, limit {LIMIT:?}", text.split(' ').count());
    assert!(worst < LIMIT, "{worst:?}");
}
