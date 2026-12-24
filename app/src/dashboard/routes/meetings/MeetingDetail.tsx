import { useRef, useState } from "react";
import type { ReactNode } from "react";
import { Link, useNavigate, useParams } from "react-router";
import { commands, events } from "@/lib/bindings";
import type { ExportFormat, JobState, MeetingSegment } from "@/lib/bindings";
import { clock, dayLabel, timeOfDay } from "@/lib/format";
import { errorMessage, fileSrc } from "@/lib/platform";
import { Action, Button, Empty, Progress, Select, useToast } from "@/dashboard/components/ui";
import { useEvent, useLoad } from "@/dashboard/hooks";
import { jobNews, recordingTitle } from "@/dashboard/routes/meetings/MeetingsList";

const formats: ExportFormat[] = ["Md", "Txt", "Srt", "Json"];

function inline(text: string): ReactNode {
  const parts = text.split(/(\*\*[^*]+\*\*)/g);
  return parts.map((p, i) => (p.startsWith("**") && p.endsWith("**") ? <strong key={i}>{p.slice(2, -2)}</strong> : p));
}

export function Markdown({ text }: { text: string }) {
  const blocks: ReactNode[] = [];
  let bullets: string[] = [];
  const flush = () => {
    if (bullets.length) {
      blocks.push(
        <ul key={blocks.length} className="mb-4 list-disc space-y-1 pl-5">
          {bullets.map((b, i) => (
            <li key={i}>{inline(b)}</li>
          ))}
        </ul>,
      );
      bullets = [];
    }
  };
  for (const raw of text.split("\n")) {
    const line = raw.trim();
    if (line.startsWith("- ") || line.startsWith("* ")) {
      bullets.push(line.slice(2));
      continue;
    }
    flush();
    if (!line) continue;
    const h = line.match(/^#{1,6}\s+(.*)$/);
    if (h) blocks.push(<h3 key={blocks.length} className="mt-2 mb-1">{h[1]}</h3>);
    else blocks.push(<p key={blocks.length} className="mb-3">{inline(line)}</p>);
  }
  flush();
  return <div>{blocks}</div>;
}

function progressOf(s: JobState): number | null {
  if (typeof s === "object" && s.Running) return s.Running.progress == null ? null : Math.round(s.Running.progress * 100);
  return null;
}

function busyJob(s: JobState): boolean {
  return s === "Queued" || (typeof s === "object" && Boolean(s.Running));
}

const speakers: Record<MeetingSegment["speaker"], string> = { Me: "You", Them: "Them", Unknown: "Someone" };

export function MeetingDetailPage() {
  const { id: rawId } = useParams();
  const id = Number(rawId);
  const navigate = useNavigate();
  const toast = useToast();
  const audio = useRef<HTMLAudioElement>(null);
  const { data, error, reload, setData } = useLoad(() => commands.recordingGet(id), id);
  const [active, setActive] = useState<number | null>(null);
  const [titleDraft, setTitleDraft] = useState<string | null>(null);
  const [format, setFormat] = useState<ExportFormat>("Md");

  useEvent(events.jobEvent, (e) => {
    if (e.id !== id) return;
    setData((d) => (d ? { ...d, recording: { ...d.recording, [e.kind === "Transcribe" ? "transcript" : "summary"]: e.state } } : d));
    if (e.state === "Done") void reload();
    if (typeof e.state === "object" && e.state.Failed) toast.push(`${e.kind} failed: ${e.state.Failed.error}`, { tone: "error" });
  });

  const act = async (fn: () => Promise<unknown>) => {
    try {
      await fn();
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };

  if (error) return <Empty title="Recording not found">{error}</Empty>;
  if (!data) return null;
  const rec = data.recording;
  const segments = data.segments;

  const saveTitle = () =>
    act(async () => {
      if (titleDraft === null) return;
      const next = titleDraft.trim();
      setTitleDraft(null);
      if (next === (rec.title ?? "")) return;
      const updated = await commands.recordingUpdate(id, next, null);
      setData((d) => (d ? { ...d, recording: updated } : d));
    });

  const seek = (seg: MeetingSegment, i: number) => {
    setActive(i);
    const el = audio.current;
    if (el) {
      el.currentTime = seg.start_ms / 1000;
      void el.play?.()?.catch?.(() => {});
    }
  };

  const transcribing = busyJob(rec.transcript);
  const summarizing = busyJob(rec.summary);
  const pct = progressOf(rec.transcript);
  const failure = (job: JobState, name: string) => (typeof job === "object" && job.Failed ? jobNews(job, name) : null);
  const transcriptFailed = failure(rec.transcript, "The transcript");
  const summaryFailed = failure(rec.summary, "The summary");

  return (
    <>
      <p className="small">
        <Link to="/meetings">Meetings</Link>
      </p>
      <div className="head mt-2">
        <div className="min-w-0 flex-1 basis-80">
          <h1 className="sr-only">{recordingTitle(rec)}</h1>
          <input
            aria-label="Title"
            value={titleDraft ?? rec.title ?? ""}
            placeholder="Untitled meeting"
            onChange={(e) => setTitleDraft(e.target.value)}
            onBlur={saveTitle}
            onKeyDown={(e) => {
              if (e.key === "Enter") e.currentTarget.blur();
              if (e.key === "Escape") setTitleDraft(null);
            }}
            className="title-in"
          />
          <p className="small soft">
            {dayLabel(rec.created_at)}, {timeOfDay(rec.created_at)}, {clock(rec.duration_ms)}
            {rec.channels !== 2 && ", one channel"}
            {rec.imported_from_v1 && ", from VoiceFlow 1"}
          </p>
        </div>
        <div className="acts">
          <Select aria-label="Export format" value={format} onChange={(e) => setFormat(e.target.value as ExportFormat)}>
            {formats.map((f) => (
              <option key={f} value={f}>
                {f === "Md" ? "Markdown" : f === "Txt" ? "Plain text" : f === "Srt" ? "Subtitles (SRT)" : "JSON"}
              </option>
            ))}
          </Select>
          <Button
            onClick={() =>
              act(async () => {
                const path = await commands.recordingExport(id, format);
                toast.push(<span className="wrap-anywhere">Exported to {path}</span>);
              })
            }
          >
            Export
          </Button>
        </div>
      </div>

      <audio ref={audio} controls preload="metadata" src={fileSrc(rec.audio_path)} className="w-full" data-testid="player" aria-label="Recording" />
      <p className="small soft mt-2 truncate" title={rec.audio_path}>
        {rec.audio_path.split("/").pop()}
      </p>

      <section className="mt-8">
        <div className="head mb-2">
          <h2>In short</h2>
          <Button onClick={() => act(() => commands.recordingSummarize(id))} disabled={summarizing || segments.length === 0}>
            {rec.summary_text ? "Summarize again" : "Summarize"}
          </Button>
        </div>
        {summarizing && <p role="status" className="soft">Writing the summary with your AI service…</p>}
        {summaryFailed && <p className="alert">{summaryFailed.text}</p>}
        {rec.summary_text ? <Markdown text={rec.summary_text} /> : !summarizing && !summaryFailed && <p className="soft">Summaries use the AI service set in Settings.</p>}
      </section>

      <section className="mt-8">
        <div className="head mb-2">
          <h2>What was said</h2>
          {transcribing ? (
            <Button onClick={() => act(() => commands.recordingCancelJob(id))}>Stop</Button>
          ) : (
            <Button onClick={() => act(() => commands.recordingTranscribe(id, null))}>{segments.length ? "Write it down again" : "Write it down"}</Button>
          )}
        </div>
        {transcribing && (
          <div className="mb-5 grid gap-2">
            <Progress value={pct ?? 0} label="Transcription progress" />
            <p className="small soft">{rec.transcript === "Queued" ? "Waiting its turn" : pct === null ? "Writing it down" : `Writing it down, ${pct}%`}</p>
          </div>
        )}
        {transcriptFailed && <p className="alert">{transcriptFailed.text}. The recording is safe.</p>}
        {segments.length === 0 && !transcribing && !transcriptFailed && <p className="soft">Not written down yet. It happens on this computer.</p>}
        <ol>
          {segments.map((s, i) => (
            <li key={`${s.start_ms}-${i}`}>
              <button type="button" aria-current={active === i ? "true" : undefined} onClick={() => seek(s, i)} className="turn">
                <span>
                  <span className="block">{speakers[s.speaker]}</span>
                  <span className="small soft num">{clock(s.start_ms)}</span>
                </span>
                <span>{s.text}</span>
              </button>
            </li>
          ))}
        </ol>
      </section>

      <p className="mt-10">
        <Action
          className="alert"
          onClick={() =>
            act(async () => {
              await commands.recordingDelete(id);
              toast.push(`Deleted ${recordingTitle(rec)}`);
              navigate("/meetings");
            })
          }
        >
          Delete this meeting
        </Action>
      </p>
    </>
  );
}
