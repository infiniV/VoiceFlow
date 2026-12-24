#![allow(clippy::print_stdout, clippy::print_stderr, reason = "command-line example: output is the point")]
use std::time::Instant;

fn main() {
    let n: usize = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(10);
    let mut ms: Vec<f64> = (0..n)
        .map(|_| {
            let t = Instant::now();
            std::hint::black_box(vf_platform::probe());
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    let runs = ms.iter().map(|m| format!("{m:.2}")).collect::<Vec<_>>().join(" ");
    ms.sort_by(f64::total_cmp);
    println!("n={n} runs_ms=[{runs}] p50={:.2} min={:.2} max={:.2}", ms[n / 2], ms[0], ms[n - 1]);
}
