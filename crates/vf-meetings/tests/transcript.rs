use std::path::PathBuf;
use vf_core::{
    Channel, ExportFormat, JobState, MeetingSegment, Recording, RecordingId, RecordingState, Speaker, TimedText,
};
use vf_meetings::{channels_for, export, merge_channels};

fn tt(start_ms: u64, end_ms: u64, text: &str) -> TimedText {
    TimedText { start_ms, end_ms, text: text.into() }
}

fn seg(start_ms: u64, end_ms: u64, speaker: Speaker, text: &str) -> MeetingSegment {
    MeetingSegment { start_ms, end_ms, speaker, text: text.into() }
}

fn recording() -> Recording {
    Recording {
        id: RecordingId(7),
        title: Some("Weekly sync".into()),
        audio_path: PathBuf::from("7.wav"),
        duration_ms: 3_667_500,
        channels: 2,
        sources: vec![],
        state: RecordingState::Finished,
        transcript: JobState::Done,
        summary: JobState::Done,
        summary_text: Some("We agreed to ship on Friday.".into()),
        notes: None,
        created_at: "2026-12-24T15:00:00Z".into(),
        updated_at: "2026-12-24T16:01:07Z".into(),
        imported_from_v1: false,
    }
}

fn golden_segments() -> Vec<MeetingSegment> {
    vec![
        seg(0, 2_500, Speaker::Me, "Hi, can you hear me?"),
        seg(2_000, 4_200, Speaker::Them, "Yes, loud and clear."),
        seg(5_000, 6_000, Speaker::Me, "   "),
        seg(3_661_250, 3_665_000, Speaker::Them, "Let's wrap up at the hour."),
        seg(3_665_000, 3_667_500, Speaker::Unknown, "  (laughter)  "),
    ]
}

#[test]
fn merge_orders_segments_by_time_and_labels_channels() {
    let left = [tt(1_000, 2_000, " a "), tt(5_000, 6_000, "c"), tt(7_000, 7_100, "  ")];
    let right = [tt(0, 500, "x"), tt(3_000, 4_000, "b"), tt(5_000, 5_500, "d")];
    let merged = merge_channels(&left, &right);
    assert_eq!(
        merged,
        vec![
            seg(0, 500, Speaker::Them, "x"),
            seg(1_000, 2_000, Speaker::Me, "a"),
            seg(3_000, 4_000, Speaker::Them, "b"),
            seg(5_000, 5_500, Speaker::Them, "d"),
            seg(5_000, 6_000, Speaker::Me, "c"),
        ]
    );
    assert!(merged.windows(2).all(|w| w[0].start_ms <= w[1].start_ms));
    assert!(merge_channels(&[], &[]).is_empty());
}

#[test]
fn channels_follow_the_layout() {
    assert_eq!(channels_for(2), vec![Channel::Left, Channel::Right]);
    assert_eq!(channels_for(1), vec![Channel::Mono]);
}

#[test]
fn srt_matches_the_golden_file() {
    let got = export(&recording(), &golden_segments(), ExportFormat::Srt);
    let want = include_str!("golden/meeting.srt");
    std::fs::write("/data/voiceflow-v2/evidence/meetings/meeting.srt", &got).ok();
    assert_eq!(got, want);
}

#[test]
fn txt_md_and_json_exports() {
    let r = recording();
    let segs = golden_segments();
    assert_eq!(
        export(&r, &segs, ExportFormat::Txt),
        "[00:00:00] Me: Hi, can you hear me?\n[00:00:02] Them: Yes, loud and clear.\n\
         [01:01:01] Them: Let's wrap up at the hour.\n[01:01:05] (laughter)\n"
    );
    let md = export(&r, &segs, ExportFormat::Md);
    assert!(md.starts_with("# Weekly sync\n\n**Date:** 2026-12-24T15:00:00Z  \n**Duration:** 01:01:07\n"));
    assert!(md.contains("\n## Summary\n\nWe agreed to ship on Friday.\n"));
    assert!(!md.contains("## Notes"));
    assert!(md.ends_with("[00:00:02] **Them:** Yes, loud and clear.\n[01:01:01] **Them:** Let's wrap up at the hour.\n[01:01:05] (laughter)\n"));
    let untitled = Recording { title: None, summary_text: None, notes: Some("call Bob".into()), ..r.clone() };
    let md = export(&untitled, &[], ExportFormat::Md);
    assert!(md.starts_with("# Recording 7\n") && md.contains("## Notes\n\ncall Bob\n") && !md.contains("Summary"));

    let json: serde_json::Value = serde_json::from_str(&export(&r, &segs, ExportFormat::Json)).unwrap();
    assert_eq!(json["id"], 7);
    assert_eq!(json["title"], "Weekly sync");
    assert_eq!(json["duration_ms"], 3_667_500);
    assert_eq!(json["summary"], "We agreed to ship on Friday.");
    assert_eq!(json["segments"].as_array().unwrap().len(), 4);
    assert_eq!(json["segments"][1]["speaker"], "Them");
    let back: Vec<MeetingSegment> = serde_json::from_value(json["segments"].clone()).unwrap();
    assert_eq!(back[0], segs[0]);
}
