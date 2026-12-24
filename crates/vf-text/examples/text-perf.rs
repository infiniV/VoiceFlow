//! Perf probe: `rules::apply` plus `replace::apply` on 1,000 words with 500 active rules.
//! Run with `cargo run --release -p vf-text --example text-perf [iterations]`.
#![allow(clippy::print_stdout, clippy::print_stderr, reason = "command-line example: output is the point")]

use std::time::Instant;
use vf_core::{EntryStatus, MatchMode, ReplacementRule, RulePhase};
use vf_text::{replace, rules};

const COMMON: &[&str] = &[
    "the", "and", "we", "need", "to", "ship", "this", "build", "before", "friday", "so", "um", "please", "check",
    "comma", "with", "team", "about", "deploy", "cluster", "period", "it", "works", "on", "my", "machine", "uh",
    "review", "pull", "request", "tomorrow", "morning", "new", "line", "meeting", "notes", "for", "customer", "call",
];

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn word(&mut self, len: usize) -> String {
        (0..len).map(|_| (b'a' + (self.next() % 26) as u8) as char).collect()
    }
}

fn rule(id: i64, pattern: String, mode: MatchMode, replace: String) -> ReplacementRule {
    ReplacementRule {
        id,
        entry: None,
        pattern,
        mode,
        replace,
        apps: Vec::new(),
        priority: 0,
        phase: RulePhase::Both,
        status: EntryStatus::Active,
        hit_count: 0,
        last_hit_at: None,
    }
}

fn fixture(fuzzy_share: usize) -> (String, Vec<ReplacementRule>) {
    let mut rng = Lcg(42);
    let mut set = Vec::with_capacity(500);
    let mut heard = Vec::new();
    for id in 0..500i64 {
        let len = 5 + (rng.next() % 6) as usize;
        let mode = if (id as usize) < fuzzy_share {
            MatchMode::Fuzzy
        } else if id % 10 == 0 {
            MatchMode::Exact
        } else {
            MatchMode::WordCi
        };
        let pattern = if mode == MatchMode::WordCi && id % 3 == 0 {
            format!("{} {} {}", rng.word(len), rng.word(3), rng.word(4))
        } else {
            rng.word(len)
        };
        let replace = format!("Term{id}");
        heard.push(pattern.clone());
        set.push(rule(id + 1, pattern, mode, replace));
    }
    let mut words: Vec<String> = Vec::with_capacity(1000);
    while words.len() < 1000 {
        if rng.next().is_multiple_of(20) {
            let h = &heard[(rng.next() % heard.len() as u64) as usize];
            words.extend(h.split(' ').map(str::to_string));
        } else {
            words.push(COMMON[(rng.next() % COMMON.len() as u64) as usize].to_string());
        }
    }
    words.truncate(1000);
    (words.join(" "), set)
}

fn run(label: &str, fuzzy_share: usize, iterations: usize) {
    let (text, set) = fixture(fuzzy_share);
    let cfg = vf_core::Text::default();
    let mut samples = Vec::with_capacity(iterations);
    let mut hits = 0;
    for _ in 0..iterations {
        let t = Instant::now();
        let cleaned = rules::apply(&text, &cfg);
        let (out, h) = replace::apply(&cleaned, &set, None, RulePhase::PostStt);
        samples.push(t.elapsed().as_secs_f64() * 1000.0);
        hits = h.len();
        std::hint::black_box(out);
    }
    let count = |m: MatchMode| set.iter().filter(|r| r.mode == m).count();
    let mix = format!(
        "WordCi={} Exact={} Fuzzy={}",
        count(MatchMode::WordCi),
        count(MatchMode::Exact),
        count(MatchMode::Fuzzy)
    );
    samples.sort_by(f64::total_cmp);
    let pct = |p: f64| samples[((samples.len() - 1) as f64 * p) as usize];
    println!(
        "{label}: words=1000 rules=500 ({mix}) n={iterations} distinct_rule_hits={hits} \
         min={:.3}ms p50={:.3}ms p95={:.3}ms p99={:.3}ms max={:.3}ms",
        samples[0],
        pct(0.5),
        pct(0.95),
        pct(0.99),
        samples[samples.len() - 1]
    );
}

fn main() {
    let iterations = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1000);
    run("mixed", 50, iterations);
    run("all fuzzy", 500, iterations);
}
