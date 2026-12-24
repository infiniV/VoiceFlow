mod common;

use common::{FakeClock, FakeSource, read_pcm16, tmp};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vf_core::{DeviceKind, JobState, Recording, RecordingId, RecordingState};
use vf_meetings::{Recorder, Recovered, read_wav_info, recover};

fn row(id: i64, path: &Path, state: RecordingState) -> Recording {
    Recording {
        id: RecordingId(id),
        title: None,
        audio_path: path.to_path_buf(),
        duration_ms: 0,
        channels: 2,
        sources: vec![DeviceKind::Mic, DeviceKind::Loopback],
        state,
        transcript: JobState::Idle,
        summary: JobState::Idle,
        summary_text: None,
        notes: None,
        created_at: String::new(),
        updated_at: String::new(),
        imported_from_v1: false,
    }
}

/// Records `secs` of stereo audio and copies the file mid-recording, before `stop` fixes the header: the state a
/// crash leaves behind.
fn crashed_recording(name: &str, secs: u64) -> PathBuf {
    let live = tmp(&format!("{name}.live.wav"));
    let clock = Arc::new(FakeClock::default());
    let (mic, mic_feed) = FakeSource::create(DeviceKind::Mic);
    let (lb, lb_feed) = FakeSource::create(DeviceKind::Loopback);
    let rec = Recorder::start(Some(mic), Some(lb), &live, clock.clone()).unwrap();
    for i in 1..=secs * 10 {
        clock.advance(100);
        mic_feed.send(i * 100, vec![0.2; 1600]);
        lb_feed.send(i * 100, vec![-0.2; 1600]);
    }
    clock.advance(0);
    let crashed = tmp(&format!("{name}.wav"));
    std::fs::copy(&live, &crashed).unwrap();
    clock.release();
    rec.stop().unwrap();
    std::fs::remove_file(&live).unwrap();
    crashed
}

#[test]
fn truncated_wavs_of_unfinished_rows_are_repaired() {
    let dir = tmp("rec-dir").with_extension("d");
    std::fs::create_dir_all(&dir).unwrap();

    // Crash copy with a stale header, then a torn write: half a stereo frame at the end.
    let a = crashed_recording("a", 12);
    let on_disk = std::fs::metadata(&a).unwrap().len();
    let stale = read_wav_info(&a).unwrap().declared_bytes;
    assert!(stale < on_disk - 44, "the header lags the data");
    std::fs::OpenOptions::new().append(true).open(&a).unwrap().write_all(&[1, 2, 3]).unwrap();
    let data_bytes = on_disk - 44;
    let want_ms = data_bytes / 4 * 1000 / 16_000;

    // A file whose header was never updated (sizes 0), resolved relative to `dir`.
    let b_rel = PathBuf::from("b.wav");
    let mut b = std::fs::read(&a).unwrap();
    b.truncate(44 + 16_000 * 2 * 3 + 1);
    b[4..8].copy_from_slice(&36u32.to_le_bytes());
    b[40..44].copy_from_slice(&0u32.to_le_bytes());
    std::fs::write(dir.join(&b_rel), &b).unwrap();

    let finished = crashed_recording("finished", 1);
    let finished_len = std::fs::metadata(&finished).unwrap().len();
    let garbage = dir.join("garbage.wav");
    std::fs::write(&garbage, b"not a wav at all, just text").unwrap();

    let rows = vec![
        row(1, &a, RecordingState::Recording),
        row(2, &b_rel, RecordingState::Paused),
        row(3, &finished, RecordingState::Finished),
        row(4, &dir.join("missing.wav"), RecordingState::Recording),
        row(5, &garbage, RecordingState::Recording),
    ];
    let got = recover(&dir, &rows);
    assert_eq!(
        got,
        vec![
            Recovered { id: RecordingId(1), duration_ms: want_ms, channels: 2 },
            Recovered { id: RecordingId(2), duration_ms: 1500, channels: 2 },
        ]
    );
    assert!(want_ms >= 11_700, "nearly all of the 12 s survives: {want_ms} ms");

    let fixed = read_wav_info(&a).unwrap();
    assert_eq!((fixed.declared_bytes, fixed.file_bytes), (data_bytes, on_disk), "partial frame dropped, header fixed");
    let (channels, samples) = read_pcm16(&a);
    assert_eq!(channels, 2);
    assert_eq!(samples[1000], (0.2 * i16::MAX as f32) as i16);
    assert_eq!(samples[1001], (-0.2 * i16::MAX as f32) as i16);
    let fixed_b = read_wav_info(&dir.join(&b_rel)).unwrap();
    assert_eq!(fixed_b.declared_bytes, 16_000 * 2 * 3);
    assert_eq!(std::fs::metadata(&finished).unwrap().len(), finished_len, "finished rows are left alone");
}
