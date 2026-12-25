use std::time::{Duration, Instant};
use vf_core::*;
use vf_store::Store;

const ROWS: usize = 50_000;
const RUNS: usize = 20;
const GATE: Duration = Duration::from_millis(100);

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn unit(&mut self) -> f64 {
        self.next() as f64 / (1u64 << 31) as f64
    }
}

fn vocabulary(n: usize) -> Vec<String> {
    const SYL: [&str; 24] = [
        "ka", "lo", "mi", "ten", "ra", "so", "vel", "di", "an", "port", "ex", "um", "ber", "ci", "tor", "na", "gle",
        "pre", "sto", "qua", "fin", "der", "ol", "zu",
    ];
    let mut rng = Lcg(7);
    let mut words: Vec<String> = Vec::with_capacity(n);
    while words.len() < n {
        let len = 1 + (rng.next() % 3) as usize;
        let w: String = (0..len).map(|_| SYL[(rng.next() % SYL.len() as u64) as usize]).collect();
        if !words.contains(&w) {
            words.push(w);
        }
    }
    words
}

fn record(i: usize, pasted: String) -> DictationRecord {
    DictationRecord {
        id: None,
        created_at: format!(
            "2026-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            1 + i / 4600 % 12,
            1 + i / 160 % 28,
            i / 60 % 24,
            i % 60,
            i % 59
        ),
        app: Some(AppId("foot".into())),
        raw: pasted.clone(),
        after_rules: pasted.clone(),
        after_llm: None,
        pasted,
        fin: None,
        edit_rate: None,
        audio_ms: 3000,
        stt_model: ModelId("cohere-2-nano-q8".into()),
        llm_model: None,
        t_stt_ms: 100,
        t_tail_ms: 50,
        t_rules_ms: 1,
        t_llm_ms: None,
        t_paste_ms: 20,
        delivery: Delivery::Pasted { method: InjectMethod::VirtualKeyboard },
        saved: false,
        outcome: Some(Outcome::Delivered),
        ended_at: None,
        has_audio: false,
        pauses: Vec::new(),
        sent_to: SentTo::Nobody,
    }
}

#[test]
#[ignore = "perf gate; run in release"]
fn fts_search_over_50k_rows_is_under_100ms() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("voiceflow.db")).unwrap();
    let vocab = vocabulary(3000);
    let mut rng = Lcg(42);
    let t = Instant::now();
    for i in 0..ROWS {
        let n = 8 + (rng.next() % 23) as usize;
        let mut words: Vec<&str> =
            (0..n).map(|_| vocab[(vocab.len() as f64 * rng.unit().powi(3)) as usize].as_str()).collect();
        if i % 5000 == 0 {
            words.push("kubernetes");
        }
        let id = store.insert_dictation(&record(i, words.join(" ")), None).unwrap();
        if i % 1000 == 0 {
            store.set_fin(id, &format!("{} edited", words.join(" ")), 0.1).unwrap();
        }
    }
    println!("inserted {ROWS} rows in {:?}", t.elapsed());

    let common = vocab[0].clone();
    let mid = vocab[200].clone();
    let prefix: String = vocab[40].chars().take(3).collect();
    let cases: Vec<(&str, String, u32)> = vec![
        ("rare term (10 rows)", "kubernetes".into(), 0),
        ("most common term", common.clone(), 0),
        ("most common term, page 20", common.clone(), 1000),
        ("two terms AND", format!("{} {mid}", vocab[1]), 0),
        ("3-letter prefix", prefix, 0),
        ("term in fin only", "edited".into(), 0),
        ("no match", "zzzqqq".into(), 0),
    ];
    let mut worst = Duration::ZERO;
    println!("{:<28} {:>8} {:>10} {:>10} {:>10}", "query", "total", "p50", "max", "runs");
    for (name, search, offset) in &cases {
        let q = HistoryQuery { search: Some(search.clone()), offset: *offset, limit: 50 };
        let first = store.list_dictations(&q).unwrap();
        let mut times: Vec<Duration> = (0..RUNS)
            .map(|_| {
                let t = Instant::now();
                let page = store.list_dictations(&q).unwrap();
                let el = t.elapsed();
                assert_eq!(page.total, first.total);
                el
            })
            .collect();
        times.sort();
        let max = *times.last().unwrap();
        worst = worst.max(max);
        println!("{name:<28} {:>8} {:>10.2?} {:>10.2?} {RUNS:>10}", first.total, times[RUNS / 2], max);
        match *name {
            "rare term (10 rows)" => assert_eq!(first.total, 10),
            "term in fin only" => assert_eq!(first.total, 50),
            "no match" => assert_eq!(first.total, 0),
            _ => assert!(first.total > 0),
        }
        assert!(first.items.windows(2).all(|w| w[0].created_at >= w[1].created_at), "newest first");
    }
    println!("worst single call: {worst:?} (gate {GATE:?})");
    assert!(worst < GATE, "worst {worst:?} >= {GATE:?}");
}
