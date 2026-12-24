import { useRef, useState } from "react";
import type { ReactNode } from "react";
import { useNavigate, useParams } from "react-router";
import { ArrowLeft, Download, FileText, Sparkles, Trash2, X } from "lucide-react";
import { commands, events } from "@/lib/bindings";
import type { ExportFormat, JobState, MeetingSegment } from "@/lib/bindings";
import { clock, dayLabel, jobLabel, timeOfDay } from "@/lib/format";
import { errorMessage, fileSrc } from "@/lib/platform";
import { Badge, Button, Empty, Panel, Progress, Select, useToast } from "@/dashboard/components/ui";
import { useEvent, useLoad } from "@/dashboard/hooks";
import { jobTone, recordingTitle } from "@/dashboard/routes/meetings/MeetingsList";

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
    if (h) blocks.push(<h3 key={blocks.length} className="eyebrow mt-2 mb-2">{h[1]}</h3>);
    else blocks.push(<p key={blocks.length} className="mb-3">{inline(line)}</p>);
  }
  flush();
  return <div className="text-[15px] leading-relaxed">{blocks}</div>;
}

function progressOf(s: JobState): number | null {
  if (typeof s === "object" && s.Running) return s.Running.progress == null ? null : Math.round(s.Running.progress * 100);
  return null;
}

function busyJob(s: JobState): boolean {
  return s === "Queued" || (typeof s === "object" && Boolean(s.Running));
}

function SpeakerLabel({ speaker }: { speaker: MeetingSegment["speaker"] }) {
  const cls = speaker === "Me" ? "text-accent" : speaker === "Them" ? "text-fg" : "text-muted";
  return <span className={`font-mono text-[11px] tracking-[0.2em] uppercase ${cls}`}>{speaker === "Unknown" ? "?" : speaker}</span>;
}

export function MeetingDetailPage() {
  const { id: rawId } = useParams();
  const id = Number(rawId);
  const navigate = useNavigate();
  const toast = useToast();
  const audio = useRef<HTMLAudioElement>(null);
  const { data, error, reload, setData } = useLoad(() => commands.recordingGet(id), [id]);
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

  return (
    <div className="enter">
      <button type="button" onClick={() => navigate("/meetings")} className="mb-8 inline-flex items-center gap-2 text-sm text-muted hover:text-fg">
        <ArrowLeft size={15} /> Meetings
      </button>
      <header className="mb-8">
        <p className="eyebrow mb-3">
          {dayLabel(rec.created_at)} · {timeOfDay(rec.created_at)} · {clock(rec.duration_ms)}
        </p>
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
          className="w-full bg-transparent font-display text-4xl leading-[1.05] font-medium tracking-tight outline-none placeholder:text-muted md:text-5xl"
        />
        <div className="mt-4 flex flex-wrap items-center gap-2">
          {rec.imported_from_v1 && <Badge tone="muted">v1</Badge>}
          <Badge tone="muted">{rec.channels === 2 ? "stereo · mic L / system R" : "mono"}</Badge>
          <Badge tone={jobTone(rec.transcript)}>transcript {jobLabel(rec.transcript)}</Badge>
          <Badge tone={jobTone(rec.summary)}>summary {jobLabel(rec.summary)}</Badge>
        </div>
      </header>

      <Panel className="mb-6 px-5 py-4">
        <audio ref={audio} controls preload="metadata" src={fileSrc(rec.audio_path)} className="w-full" data-testid="player" />
        <p className="mt-2 truncate font-mono text-[11px] text-muted" title={rec.audio_path}>
          {rec.audio_path.split("/").pop()}
        </p>
      </Panel>

      <div className="grid gap-6 lg:grid-cols-[minmax(0,1fr)_340px]">
        <Panel className="px-6 py-5">
          <div className="mb-4 flex items-center justify-between gap-3">
            <h2 className="eyebrow">Transcript</h2>
            {transcribing ? (
              <Button size="sm" variant="ghost" onClick={() => act(() => commands.recordingCancelJob(id))}>
                <X size={13} /> Cancel
              </Button>
            ) : (
              <Button size="sm" onClick={() => act(() => commands.recordingTranscribe(id, null))}>
                <FileText size={13} /> {segments.length ? "Re-transcribe" : "Transcribe"}
              </Button>
            )}
          </div>
          {transcribing && (
            <div className="mb-5 space-y-2">
              <Progress value={pct ?? 0} label="Transcription progress" />
              <p className="font-mono text-xs text-muted">{rec.transcript === "Queued" ? "queued" : pct === null ? "transcribing" : `${pct}%`}</p>
            </div>
          )}
          {segments.length === 0 && !transcribing && <p className="py-8 text-center text-sm text-muted">No transcript yet. Transcription runs on this machine.</p>}
          <ol className="-mx-2 space-y-0.5">
            {segments.map((s, i) => (
              <li key={`${s.start_ms}-${i}`}>
                <button
                  type="button"
                  aria-current={active === i ? "true" : undefined}
                  onClick={() => seek(s, i)}
                  className={`grid w-full grid-cols-[56px_48px_1fr] items-baseline gap-2 rounded-md px-2 py-2 text-left transition-colors ${active === i ? "bg-accent/10" : "hover:bg-secondary"}`}
                >
                  <span className="font-mono text-xs text-muted tabular-nums">{clock(s.start_ms)}</span>
                  <SpeakerLabel speaker={s.speaker} />
                  <span className="text-[15px] leading-relaxed">{s.text}</span>
                </button>
              </li>
            ))}
          </ol>
        </Panel>

        <div className="space-y-6">
          <Panel className="px-5 py-5">
            <div className="mb-4 flex items-center justify-between gap-3">
              <h2 className="eyebrow">Summary</h2>
              <Button size="sm" onClick={() => act(() => commands.recordingSummarize(id))} disabled={summarizing || segments.length === 0}>
                <Sparkles size={13} /> {rec.summary_text ? "Redo" : "Summarize"}
              </Button>
            </div>
            {summarizing && <div className="shimmer mb-3 h-16 rounded-md" />}
            {rec.summary_text ? <Markdown text={rec.summary_text} /> : !summarizing && <p className="text-sm text-muted">Summaries use the LLM provider set in Settings.</p>}
          </Panel>

          <Panel className="px-5 py-5">
            <h2 className="eyebrow mb-4">Export</h2>
            <div className="flex gap-2">
              <Select aria-label="Export format" value={format} onChange={(e) => setFormat(e.target.value as ExportFormat)} className="flex-1">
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
                    toast.push(
                      <span>
                        Exported to <span className="font-mono text-xs break-all">{path}</span>
                      </span>,
                    );
                  })
                }
              >
                <Download size={14} /> Export
              </Button>
            </div>
          </Panel>

          <Button
            variant="danger"
            className="w-full"
            onClick={() =>
              act(async () => {
                await commands.recordingDelete(id);
                toast.push(`Deleted ${recordingTitle(rec)}`);
                navigate("/meetings");
              })
            }
          >
            <Trash2 size={14} /> Delete recording
          </Button>
        </div>
      </div>
    </div>
  );
}
