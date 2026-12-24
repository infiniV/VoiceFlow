import type { JobState, MeetingEvent, Recording, RecordingState } from "@/lib/bindings";
import { span } from "@/lib/format";

export function recordingTitle(r: Recording): string {
  return r.title?.trim() || "Untitled meeting";
}

export const busy = (s: JobState): boolean => s === "Queued" || (typeof s === "object" && Boolean(s.Running));

export function progressOf(s: JobState): number | null {
  const p = typeof s === "object" ? s.Running?.progress : null;
  return p == null ? null : Math.round(p * 100);
}

/** What the transcript or the summary is doing, when that is news. Done and never asked for are not. */
export function jobNews(s: JobState, kind: "transcript" | "summary"): { text: string; bad: boolean } | null {
  if (typeof s === "object" && s.Failed) {
    return { text: `The ${kind} failed: ${s.Failed.error.replace(/\.$/, "")}.${kind === "transcript" ? " The recording is safe." : ""}`, bad: true };
  }
  if (!busy(s)) return null;
  if (kind === "summary") return { text: "Writing the summary", bad: false };
  if (s === "Queued") return { text: "Waiting its turn", bad: false };
  const p = progressOf(s);
  return { text: p === null ? "Writing it down" : `Writing it down, ${p}%`, bad: false };
}

/** Why a recording is shorter than the meeting was. */
export function cutShort(state: RecordingState): string | null {
  const why: Partial<Record<RecordingState, string>> = {
    OutOfSpace: "The disk got full, so the recording stopped early.",
    WriteFailed: "The recording couldn't be saved any more, so it stopped early.",
    Recovered: "VoiceFlow closed while recording. This is what was saved.",
  };
  return why[state] ?? null;
}

/** What to say the moment a recording stops by itself. */
export function stopped(e: MeetingEvent): { says: string; kept: string } | null {
  const says: Partial<Record<RecordingState, string>> = {
    OutOfSpace: "The disk is full. The recording stopped.",
    WriteFailed: "The recording can't be saved any more. It stopped.",
  };
  const what = says[e.state];
  if (!what) return null;
  return { says: what, kept: e.elapsed_ms < 1000 ? "Nothing was recorded." : `The first ${span(e.elapsed_ms)} is kept.` };
}

export const live = (state: RecordingState): boolean => state === "Recording" || state === "Paused";
