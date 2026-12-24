use serde::Serialize;
use vf_core::{Channel, ExportFormat, MeetingSegment, Recording, Speaker, TimedText};

/// Channel results become Me (left) and Them (right) segments ordered by start time.
pub fn merge_channels(left: &[TimedText], right: &[TimedText]) -> Vec<MeetingSegment> {
    let mut out: Vec<MeetingSegment> = tag(left, Speaker::Me).chain(tag(right, Speaker::Them)).collect();
    out.sort_by_key(|s| (s.start_ms, s.end_ms));
    out
}

pub(crate) fn tag(texts: &[TimedText], speaker: Speaker) -> impl Iterator<Item = MeetingSegment> + '_ {
    texts.iter().filter(|t| !t.text.trim().is_empty()).map(move |t| MeetingSegment {
        start_ms: t.start_ms,
        end_ms: t.end_ms.max(t.start_ms),
        speaker,
        text: t.text.trim().to_string(),
    })
}

/// Which channels a recording with `channels` needs transcribed.
pub fn channels_for(channels: u8) -> Vec<Channel> {
    match channels {
        2 => vec![Channel::Left, Channel::Right],
        _ => vec![Channel::Mono],
    }
}

pub fn export(recording: &Recording, segments: &[MeetingSegment], format: ExportFormat) -> String {
    let segments: Vec<&MeetingSegment> = segments.iter().filter(|s| !s.text.trim().is_empty()).collect();
    match format {
        ExportFormat::Txt => txt(&segments),
        ExportFormat::Md => md(recording, &segments),
        ExportFormat::Srt => srt(&segments),
        ExportFormat::Json => json(recording, &segments),
    }
}

fn label(s: &MeetingSegment) -> String {
    match s.speaker {
        Speaker::Me => format!("Me: {}", s.text.trim()),
        Speaker::Them => format!("Them: {}", s.text.trim()),
        Speaker::Unknown => s.text.trim().to_string(),
    }
}

fn txt(segments: &[&MeetingSegment]) -> String {
    segments.iter().map(|s| format!("[{}] {}\n", hms(s.start_ms), label(s))).collect()
}

fn md(r: &Recording, segments: &[&MeetingSegment]) -> String {
    let mut out = format!("# {}\n\n", r.title.as_deref().unwrap_or(&format!("Recording {}", r.id.0)));
    out += &format!("**Date:** {}  \n**Duration:** {}\n", r.created_at, hms(r.duration_ms));
    if let Some(summary) = r.summary_text.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        out += &format!("\n## Summary\n\n{summary}\n");
    }
    if let Some(notes) = r.notes.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        out += &format!("\n## Notes\n\n{notes}\n");
    }
    out += "\n## Transcript\n\n";
    for s in segments {
        out += &match s.speaker {
            Speaker::Me => format!("[{}] **Me:** {}\n", hms(s.start_ms), s.text.trim()),
            Speaker::Them => format!("[{}] **Them:** {}\n", hms(s.start_ms), s.text.trim()),
            Speaker::Unknown => format!("[{}] {}\n", hms(s.start_ms), s.text.trim()),
        };
    }
    out
}

/// Overlapping cues are clipped so ranges stay monotonic, which most SRT parsers require.
fn srt(segments: &[&MeetingSegment]) -> String {
    let mut out = String::new();
    for (i, s) in segments.iter().enumerate() {
        let mut end = s.end_ms.max(s.start_ms);
        if let Some(next) = segments.get(i + 1)
            && end >= next.start_ms
        {
            end = s.start_ms.max(next.start_ms.saturating_sub(1));
        }
        out += &format!("{}\n{} --> {}\n{}\n\n", i + 1, srt_time(s.start_ms), srt_time(end), label(s));
    }
    out
}

fn json(r: &Recording, segments: &[&MeetingSegment]) -> String {
    #[derive(Serialize)]
    struct Export<'a> {
        id: i64,
        title: Option<&'a str>,
        created_at: &'a str,
        duration_ms: u64,
        channels: u8,
        summary: Option<&'a str>,
        notes: Option<&'a str>,
        segments: &'a [&'a MeetingSegment],
    }
    let doc = Export {
        id: r.id.0,
        title: r.title.as_deref(),
        created_at: &r.created_at,
        duration_ms: r.duration_ms,
        channels: r.channels,
        summary: r.summary_text.as_deref(),
        notes: r.notes.as_deref(),
        segments,
    };
    serde_json::to_string_pretty(&doc).expect("export JSON serializes") + "\n"
}

fn hms(ms: u64) -> String {
    let s = ms / 1000;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

fn srt_time(ms: u64) -> String {
    format!("{},{:03}", hms(ms), ms % 1000)
}
