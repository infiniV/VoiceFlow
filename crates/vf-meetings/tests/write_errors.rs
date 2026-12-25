//! A recording that can't be written stops at once and keeps what it has. Real files and real time: the full disk is
//! the kernel's limit on how large a file may get, in a child process, so it needs no root and no disk image.
#![cfg(unix)]

mod common;

use common::{FakeSource, Feed, read_pcm16, tmp};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use vf_core::{DeviceKind, RecordingState};
use vf_meetings::{MonotonicClock, Recorder};

const CHILD: &str = "VF_TEST_FULL_DISK";
/// How long the recording may go on after the file can't grow any more.
const AT_ONCE: Duration = Duration::from_secs(1);

/// Runs one test of this file again, in a process whose files can't get larger than `kib`.
fn with_limit(test: &str, kib: u32, path: &Path) {
    // The signal for a file that gets too large would kill the process. Ignored, the write fails, as on a full disk.
    let out = Command::new("bash")
        .args(["-c", &format!("trap '' XFSZ; ulimit -f {kib}; exec \"$0\" \"$@\"")])
        .arg(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture"])
        .env(CHILD, path)
        .output()
        .unwrap();
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success() && said.contains("1 passed"), "{said}");
}

fn child_path() -> Option<PathBuf> {
    std::env::var_os(CHILD).map(PathBuf::from)
}

/// Sends 100 ms of a steady tone every 100 ms until it is told to stop. Returns by how much its pauses were too long: a
/// busy machine lets this thread wait, and the recorder rightly has silence there.
fn feed(feed: Feed, stop: Arc<AtomicBool>) -> std::thread::JoinHandle<Duration> {
    std::thread::spawn(move || {
        let start = Instant::now();
        let (mut last, mut late) = (start, Duration::ZERO);
        for i in 1u64.. {
            std::thread::sleep(Duration::from_millis(i * 100).saturating_sub(start.elapsed()));
            if stop.load(Ordering::Relaxed) {
                return late;
            }
            late += last.elapsed().saturating_sub(Duration::from_millis(100));
            last = Instant::now();
            feed.send(i * 100, vec![0.25; 1600]);
        }
        late
    })
}

/// Records until the recorder stops by itself. Returns how long that took, and what it says and keeps.
fn record(path: &Path, during: impl FnOnce()) -> (Duration, RecordingState, u64) {
    let (mic, mic_feed) = FakeSource::create(DeviceKind::Mic);
    let rec = Recorder::start(Some(mic), None, path, Arc::new(MonotonicClock::default())).unwrap();
    let start = Instant::now();
    let stop = Arc::new(AtomicBool::new(false));
    let feeding = feed(mic_feed, stop.clone());
    during();
    while rec.state() == RecordingState::Recording {
        assert!(start.elapsed() < Duration::from_secs(15), "it never noticed");
        std::thread::sleep(Duration::from_millis(5));
    }
    let took = start.elapsed();
    let elapsed = rec.elapsed_ms();
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(rec.elapsed_ms(), elapsed, "the time stands still");
    assert_eq!(rec.levels(), (0.0, 0.0));
    stop.store(true, Ordering::Relaxed);
    let late = feeding.join().unwrap();
    let fin = rec.stop().unwrap();
    assert!(fin.duration_ms.abs_diff(elapsed) <= 250, "said {elapsed} ms, kept {} ms", fin.duration_ms);
    let (channels, samples) = read_pcm16(path);
    assert_eq!((channels, samples.len() as u64 / 16), (1, fin.duration_ms));
    let silent = Duration::from_millis(samples.iter().filter(|&&s| s == 0).count() as u64 / 16);
    let some = Duration::from_millis(fin.duration_ms / 5);
    assert!(silent < some + late, "it holds the sound: {silent:?} silent, the source was {late:?} late");
    (took, fin.state, fin.duration_ms)
}

#[test]
fn a_full_disk_stops_the_recording_at_once_and_keeps_it() {
    const KIB: u32 = 64;
    let Some(path) = child_path() else {
        return with_limit("a_full_disk_stops_the_recording_at_once_and_keeps_it", KIB, &tmp("full.wav"));
    };
    // 16 kHz, 2 bytes, one channel.
    let room = Duration::from_millis(u64::from(KIB) * 1024 / 32);
    let (took, state, kept) = record(&path, || {});
    println!("full after {room:?}, stopped after {took:?}, kept {kept} ms");
    assert_eq!(state, RecordingState::OutOfSpace);
    assert!(took < room + AT_ONCE, "full after {room:?}, stopped after {took:?}");
    assert!(room.as_millis() as u64 - kept < 100, "kept {kept} ms of {room:?}");
}

#[test]
fn a_disk_that_is_full_already_says_so() {
    let Some(path) = child_path() else {
        return with_limit("a_disk_that_is_full_already_says_so", 0, &tmp("no-room.wav"));
    };
    let (mic, mic_feed) = FakeSource::create(DeviceKind::Mic);
    let err = Recorder::start(Some(mic), None, &path, Arc::new(MonotonicClock::default())).err().unwrap();
    assert_eq!(format!("{err:#}"), "The disk is full. Make some room, then record again.");
    assert!(!mic_feed.is_open(), "the microphone is never opened");
    assert!(!path.exists());
}

#[test]
fn a_deleted_folder_stops_the_recording_at_once_and_keeps_it() {
    let path = tmp("gone").join("deep/meeting.wav");
    let _ = std::fs::remove_dir_all(tmp("gone"));
    let gone_at = Duration::from_millis(1200);
    let (took, state, kept) = record(&path, || {
        std::thread::sleep(gone_at);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    });
    assert_eq!(state, RecordingState::WriteFailed);
    assert!(took < gone_at + AT_ONCE, "stopped after {took:?}");
    assert!(kept >= 900, "kept {kept} ms");
}
