mod common;

use common::{FakeClock, FakeSource, Feed, read_pcm16, tmp};
use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;
use std::time::Instant;
use vf_core::{DeviceKind, RecordingState};
use vf_meetings::{Recorder, read_wav_info};

const STEP_MS: u64 = 100;
const MARKER: f32 = 0.5;

/// A device with its own sample clock (`rate` × 16 kHz of real time) that puts an impulse 50 ms after every wall
/// second and loses whatever it would have produced during `stalls`.
struct SimSource {
    feed: Feed,
    rate: f64,
    emitted: u64,
    stalls: Vec<(u64, u64)>,
}

impl SimSource {
    fn marker_ms(k: u64) -> u64 {
        k * 1000 + 50
    }

    fn stalled(&self, wall_ms: u64) -> bool {
        self.stalls.iter().any(|&(a, b)| wall_ms >= a && wall_ms < b)
    }

    /// Delivers the audio captured during the step that ends at `wall_ms`.
    fn step(&mut self, wall_ms: u64) {
        let end = (wall_ms as f64 * 16.0 * self.rate).floor() as u64;
        let mut chunk = vec![0.0f32; (end - self.emitted) as usize];
        let first_k = (self.emitted as f64 / (16_000.0 * self.rate)).floor() as u64;
        for k in first_k..=first_k + 1 {
            let idx = (Self::marker_ms(k) as f64 * 16.0 * self.rate).round() as u64;
            if idx >= self.emitted && idx < end {
                chunk[(idx - self.emitted) as usize] = MARKER;
            }
        }
        self.emitted = end;
        if !self.stalled(wall_ms - STEP_MS) {
            self.feed.send(wall_ms, chunk);
        }
    }
}

struct Scenario {
    pauses: Vec<(u64, u64)>,
}

impl Scenario {
    fn paused(&self, wall_ms: u64) -> bool {
        self.pauses.iter().any(|&(a, b)| wall_ms >= a && wall_ms < b)
    }
    fn paused_before(&self, wall_ms: u64) -> u64 {
        self.pauses.iter().map(|&(a, b)| b.min(wall_ms).saturating_sub(a)).sum()
    }
}

fn read_full(f: &mut impl Read, buf: &mut [u8]) -> usize {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..]).unwrap() {
            0 => break,
            k => n += k,
        }
    }
    n
}

/// Positions (in frames) of impulses on each channel.
fn find_markers(path: &std::path::Path) -> (u64, Vec<Vec<u64>>) {
    let info = read_wav_info(path).unwrap();
    let ch = info.channels as usize;
    let mut f = std::fs::File::open(path).unwrap();
    f.seek(SeekFrom::Start(info.data_offset)).unwrap();
    let mut found = vec![Vec::new(); ch];
    let mut buf = vec![0u8; 1 << 20];
    let mut sample = 0u64;
    loop {
        let n = read_full(&mut f, &mut buf);
        if n == 0 {
            break;
        }
        assert_eq!(n % 8, 0);
        for word in buf[..n].as_chunks::<8>().0 {
            if *word != [0u8; 8] {
                for pair in word.as_chunks::<2>().0 {
                    if i16::from_le_bytes(*pair).unsigned_abs() > 8000 {
                        found[(sample % ch as u64) as usize].push(sample / ch as u64);
                    }
                    sample += 1;
                }
            } else {
                sample += 4;
            }
        }
    }
    (sample / ch as u64, found)
}

#[test]
fn two_hour_recording_with_pauses_keeps_duration_and_alignment() {
    let started = Instant::now();
    let path = tmp("two-hours.wav");
    let clock = Arc::new(FakeClock::default());
    let (mic, mic_feed) = FakeSource::create(DeviceKind::Mic);
    let (lb, lb_feed) = FakeSource::create(DeviceKind::Loopback);
    let mut rec = Recorder::start(Some(mic), Some(lb), &path, clock.clone()).unwrap();

    let sc = Scenario { pauses: vec![(1_800_500, 2_100_500), (4_000_500, 4_600_500), (6_000_500, 6_060_500)] };
    let recorded_ms: u64 = 7_200_000;
    let wall_end = recorded_ms + sc.paused_before(u64::MAX);
    let lb_stalls = vec![(600_500, 608_500), (3_000_500, 3_000_800), (5_000_500, 5_030_500), (7_500_500, 7_502_500)];
    let mut mic_sim = SimSource { feed: mic_feed.clone(), rate: 1.0002, emitted: 0, stalls: vec![] };
    let mut lb_sim = SimSource { feed: lb_feed, rate: 0.9998, emitted: 0, stalls: lb_stalls.clone() };

    let mut preroll = vec![0.0f32; 8000];
    preroll[4000] = MARKER;
    mic_feed.send(0, preroll);

    let mut wall = 0;
    let mut max_elapsed_err: i64 = 0;
    while wall < wall_end {
        clock.advance(STEP_MS);
        wall += STEP_MS;
        mic_sim.step(wall);
        lb_sim.step(wall);
        if sc.pauses.iter().any(|&(a, _)| a == wall) {
            rec.pause().unwrap();
            assert_eq!(rec.state(), RecordingState::Paused);
        }
        if sc.pauses.iter().any(|&(_, b)| b == wall) {
            rec.resume().unwrap();
            assert_eq!(rec.state(), RecordingState::Recording);
        }
        let expected = wall as i64 - sc.paused_before(wall) as i64;
        max_elapsed_err = max_elapsed_err.max((rec.elapsed_ms() as i64 - expected).abs());
    }
    let elapsed = rec.elapsed_ms();
    clock.release();
    let fin = rec.stop().unwrap();
    let sim_secs = started.elapsed().as_secs_f64();

    assert_eq!((fin.channels, fin.state), (2, RecordingState::Finished));
    assert_eq!(max_elapsed_err, 0, "elapsed_ms tracks wall time minus pauses");
    let wall_minus_pauses = wall_end - sc.paused_before(wall_end);
    let duration_err = fin.duration_ms as i64 - wall_minus_pauses as i64;
    assert!(duration_err.abs() <= 1000, "duration {} vs {wall_minus_pauses}", fin.duration_ms);
    assert_eq!(elapsed, wall_minus_pauses);

    let (frames, found) = find_markers(&path);
    assert_eq!(frames * 1000 / 16_000, fin.duration_ms);
    let expected = |stalls: &[(u64, u64)]| -> Vec<u64> {
        (0..wall_end / 1000)
            .map(SimSource::marker_ms)
            .filter(|&t| t < wall_end && !sc.paused(t) && !stalls.iter().any(|&(a, b)| t >= a && t < b))
            .map(|t| (t - sc.paused_before(t)) * 16)
            .collect()
    };
    let (exp_l, exp_r) = (expected(&[]), expected(&lb_stalls));
    assert_eq!(found[0].len(), exp_l.len(), "left markers: no pre-roll, nothing from pauses, none dropped");
    assert_eq!(found[1].len(), exp_r.len(), "right markers: nothing from pauses or stalls, none dropped");
    let max_err = |found: &[u64], exp: &[u64]| {
        found.iter().zip(exp).map(|(&f, &e)| (f as i64 - e as i64).abs()).max().unwrap() as f64 / 16.0
    };
    let (err_l, err_r) = (max_err(&found[0], &exp_l), max_err(&found[1], &exp_r));
    let mut max_lr: i64 = 0;
    let mut paired = 0;
    for &l in &found[0] {
        let i = found[1].partition_point(|&r| r + 8000 < l);
        if let Some(&r) = found[1].get(i).filter(|&&r| r < l + 8000) {
            max_lr = max_lr.max((r as i64 - l as i64).abs());
            paired += 1;
        }
    }
    let lr_ms = max_lr as f64 / 16.0;
    let report = format!(
        "two_hour_recording: recorded {wall_minus_pauses} ms over {wall_end} ms wall (pauses {} ms); \
         duration_ms {} (err {duration_err} ms); markers L {} R {} (paired {paired}); max marker error L {err_l:.2} ms \
         R {err_r:.2} ms; max L-R misalignment {lr_ms:.2} ms; simulated in {sim_secs:.1} s\n",
        sc.paused_before(wall_end),
        fin.duration_ms,
        found[0].len(),
        found[1].len(),
    );
    print!("{report}");
    let _ = std::fs::write("/data/voiceflow-v2/evidence/meetings/two-hour-recording.txt", &report);
    assert!(lr_ms <= 50.0, "channels misaligned by {lr_ms} ms");
    assert!(err_l <= 50.0 && err_r <= 50.0, "marker error L {err_l} R {err_r}");
    assert!(paired > 7000);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn one_source_writes_mono_and_levels_follow_the_source() {
    let path = tmp("mono.wav");
    let clock = Arc::new(FakeClock::default());
    let (lb, feed) = FakeSource::create(DeviceKind::Loopback);
    let rec = Recorder::start(None, Some(lb), &path, clock.clone()).unwrap();
    for i in 1..=30u64 {
        clock.advance(STEP_MS);
        feed.send(i * STEP_MS, vec![0.25; 1600]);
    }
    clock.advance(0);
    let (mic_level, lb_level) = rec.levels();
    assert_eq!(mic_level, 0.0);
    assert!((lb_level - 0.25).abs() < 1e-4);
    clock.release();
    let fin = rec.stop().unwrap();
    assert!(!feed.is_open(), "stop stops the sources");
    assert_eq!((fin.channels, fin.duration_ms), (1, 3000));
    let (channels, samples) = read_pcm16(&path);
    assert_eq!((channels, samples.len()), (1, 48_000));
    assert!(samples.iter().all(|&s| s == (0.25 * i16::MAX as f32) as i16));
}

#[test]
fn a_crash_mid_recording_leaves_a_header_covering_most_of_the_audio() {
    let path = tmp("crash.wav");
    let clock = Arc::new(FakeClock::default());
    let (mic, feed) = FakeSource::create(DeviceKind::Mic);
    let rec = Recorder::start(Some(mic), None, &path, clock.clone()).unwrap();
    for i in 1..=100u64 {
        clock.advance(STEP_MS);
        feed.send(i * STEP_MS, vec![0.1; 1600]);
    }
    clock.advance(0);
    let info = read_wav_info(&path).unwrap();
    let declared_ms = info.declared_bytes / 2 * 1000 / 16_000;
    assert!(declared_ms >= 8_000, "header declares {declared_ms} ms of ~9.8 s written");
    clock.release();
    rec.stop().unwrap();
}

#[test]
fn start_needs_a_source_and_cleans_up_when_one_fails() {
    let clock = Arc::new(FakeClock::default());
    let path = tmp("none.wav");
    assert!(Recorder::start(None, None, &path, clock.clone()).is_err());
    let (mic, feed) = FakeSource::create(DeviceKind::Mic);
    let err = Recorder::start(Some(mic), Some(FakeSource::failing(DeviceKind::Loopback)), &path, clock).err().unwrap();
    assert!(format!("{err:#}").contains("device busy"));
    assert!(!feed.is_open(), "the mic that did start is stopped again");
    assert!(!path.exists());
}

#[test]
fn a_call_that_is_silent_for_a_minute_is_noticed_and_taken_back() {
    let path = tmp("quiet-call.wav");
    let clock = Arc::new(FakeClock::default());
    let (mic, mic_feed) = FakeSource::create(DeviceKind::Mic);
    let (lb, lb_feed) = FakeSource::create(DeviceKind::Loopback);
    let mut rec = Recorder::start(Some(mic), Some(lb), &path, clock.clone()).unwrap();
    let mut wall = 0;
    let mut run = |ms: u64, call: f32| {
        for _ in 0..ms / STEP_MS {
            clock.advance(STEP_MS);
            wall += STEP_MS;
            mic_feed.send(wall, vec![0.2; 1600]);
            lb_feed.send(wall, vec![call; 1600]);
        }
        clock.advance(0);
    };
    run(10_000, 0.1);
    run(59_000, 0.0);
    assert!(!rec.call_is_quiet());
    rec.pause().unwrap();
    run(30_000, 0.0);
    assert!(!rec.call_is_quiet(), "a pause does not count");
    rec.resume().unwrap();
    run(2_000, 0.0);
    assert!(rec.call_is_quiet());
    run(200, 0.1);
    assert!(!rec.call_is_quiet());
    clock.release();
    rec.stop().unwrap();
}
