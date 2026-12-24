import { useState } from "react";
import type { ReactNode } from "react";
import { Link, Navigate, useNavigate, useParams } from "react-router";
import { commands, events } from "@/lib/bindings";
import type { ExportFormat, MeetingSegment, RecordingDetail_Serialize } from "@/lib/bindings";
import { dayLabel, lasted, span, timeOfDay } from "@/lib/format";
import { errorMessage } from "@/lib/platform";
import { Action, Button, Empty, Progress, Select, useToast } from "@/dashboard/components/ui";
import { useEvent, useLoad } from "@/dashboard/hooks";
import { usePlayer } from "@/dashboard/player";
import { OfflineNote, useOffline } from "@/dashboard/components/Offline";
import { useSettings } from "@/dashboard/settings";
import { WholeStrip } from "@/dashboard/routes/meetings/Strip";
import { busy, cutShort, jobNews, live, progressOf, recordingTitle } from "@/dashboard/routes/meetings/news";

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

const formatNames: Record<ExportFormat, string> = { Md: "Markdown", Txt: "Plain text", Srt: "Subtitles (SRT)", Json: "JSON" };
const speakers: Record<MeetingSegment["speaker"], string> = { Me: "You", Them: "Them", Unknown: "Someone" };
/** How far an arrow key moves in the recording, in seconds. */
const STEP = 5;

/** The recording as light, one side above and one below. Press it to go there; it is a slider for the keyboard. */
function Scrub({ ms, at, segments, sides, onMove }: { ms: number; at: number; segments: MeetingSegment[]; sides: boolean; onMove: (ms: number) => void }) {
  const mine = segments.filter((s) => s.speaker === "Me");
  const theirs = segments.filter((s) => s.speaker !== "Me");
  const end = Math.max(1, Math.floor(ms / 1000));
  const now = Math.min(end, Math.floor(at / 1000));
  return (
    <div className="scrub">
      <WholeStrip segments={sides ? mine : segments} ms={ms} />
      {sides && <WholeStrip segments={theirs} ms={ms} flip />}
      <input
        type="range"
        aria-label="Position in the recording"
        aria-valuetext={`${span(at)} of ${span(ms)}`}
        min={0}
        max={end}
        value={now}
        onChange={(e) => onMove(Number(e.target.value) * 1000)}
        onKeyDown={(e) => {
          const by = { ArrowRight: STEP, ArrowUp: STEP, ArrowLeft: -STEP, ArrowDown: -STEP, PageUp: 60, PageDown: -60 }[e.key];
          if (!by) return;
          e.preventDefault();
          onMove(Math.min(end, Math.max(0, now + by)) * 1000);
        }}
      />
    </div>
  );
}

export function MeetingDetailPage() {
  const id = Number(useParams().id);
  const { data, error, reload, setData } = useLoad(() => commands.recordingGet(id), id);
  useEvent(events.jobEvent, (e) => {
    if (e.id !== id) return;
    setData((d) => d && { ...d, recording: { ...d.recording, [e.kind === "Transcribe" ? "transcript" : "summary"]: e.state } });
    if (e.state === "Done") void reload();
  });
  if (error) return <Empty title="This meeting can't be opened.">{error}</Empty>;
  if (!data) return null;
  if (live(data.recording.state)) return <Navigate to="/meetings/record" replace />;
  return <Meeting key={id} detail={data} onChange={(recording) => setData((d) => d && { ...d, recording })} />;
}

function Meeting({ detail: { recording: rec, segments }, onChange }: { detail: RecordingDetail_Serialize; onChange: (r: RecordingDetail_Serialize["recording"]) => void }) {
  const { id } = rec;
  const navigate = useNavigate();
  const toast = useToast();
  const { settings } = useSettings();
  const [titleDraft, setTitleDraft] = useState<string | null>(null);
  const [format, setFormat] = useState<ExportFormat>("Md");
  const [rest, setRest] = useState(0);
  const { playing, play, stop, seek } = usePlayer(
    (says) => toast.push(says, { tone: "error" }),
    () => Promise.resolve(rec.audio_path),
  );
  const at = Math.min(rec.duration_ms, playing?.ms ?? rest);

  const act = async (fn: () => Promise<unknown>) => {
    try {
      await fn();
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };
  const move = (ms: number) => {
    setRest(ms);
    seek(ms);
  };
  const playFrom = (ms: number) => {
    setRest(ms);
    void play(id, ms);
  };
  const pause = () => {
    setRest(at);
    stop();
  };

  const saveTitle = () =>
    act(async () => {
      const next = titleDraft?.trim();
      setTitleDraft(null);
      if (next === undefined || next === (rec.title ?? "")) return;
      // The command writes both, so leaving the notes out would erase them.
      onChange(await commands.recordingUpdate(id, next, rec.notes));
    });

  const said = playing || rest > 0 ? segments.findLastIndex((s) => s.start_ms <= at) : -1;
  const writing = busy(rec.transcript);
  const summing = busy(rec.summary);
  const transcript = jobNews(rec.transcript, "transcript");
  const summary = jobNews(rec.summary, "summary");
  const service = settings?.meetings.summary_provider ?? settings?.text.cleanup.provider;
  const offline = useOffline();
  const canSum = Boolean(service) && segments.length > 0 && !summing;
  const short = cutShort(rec.state);

  return (
    <>
      <p className="small">
        <Link to="/meetings">Meetings</Link>
      </p>
      <div className="head mt-2 mb-3">
        <div className="min-w-0 flex-1 basis-72">
          <h1 className="sr-only">{recordingTitle(rec)}</h1>
          <input
            aria-label="Title"
            value={titleDraft ?? rec.title ?? ""}
            placeholder="Untitled meeting"
            onChange={(e) => setTitleDraft(e.target.value)}
            onBlur={() => void saveTitle()}
            onKeyDown={(e) => {
              if (e.key === "Enter") e.currentTarget.blur();
              if (e.key === "Escape") setTitleDraft(null);
            }}
            className="title-in"
          />
          <p className="small soft">
            {dayLabel(rec.created_at)}, {timeOfDay(rec.created_at)}. {lasted(rec.duration_ms)}
            {rec.imported_from_v1 && ", from VoiceFlow 1"}.
          </p>
        </div>
        <div className="acts">
          <Select aria-label="Export format" value={format} onChange={(e) => setFormat(e.target.value as ExportFormat)}>
            {formats.map((f) => (
              <option key={f} value={f}>
                {formatNames[f]}
              </option>
            ))}
          </Select>
          <Button
            onClick={() =>
              void act(async () => {
                const path = await commands.recordingExport(id, format);
                toast.push(<span className="wrap-anywhere">Exported to {path}</span>);
              })
            }
          >
            Export
          </Button>
        </div>
      </div>
      {short && <p className="mb-3">{short}</p>}

      <Scrub ms={rec.duration_ms} at={at} segments={segments} sides={rec.channels === 2} onMove={move} />
      <div className="acts mt-2 justify-between">
        <Button onClick={() => (playing ? pause() : playFrom(at >= rec.duration_ms ? 0 : at))}>{playing ? "Pause" : "Play"}</Button>
        <span className="small soft num" aria-hidden="true">
          {span(at)} of {span(rec.duration_ms)}
        </span>
      </div>

      {(segments.length > 0 || rec.summary_text || summary) && (
        <section className="mt-8">
          <div className="head mb-2">
            <h2>In short</h2>
            {canSum && <Button disabled={offline} aria-describedby={offline ? "sum-offline" : undefined} onClick={() => void act(() => commands.recordingSummarize(id))}>{rec.summary_text ? "Summarize again" : summary?.bad ? "Try again" : "Summarize"}</Button>}
          </div>
          {canSum && offline && <OfflineNote id="sum-offline" what="no summary can be written" />}
          {summary && (
            <p role="status" className={summary.bad ? "alert" : "soft"}>
              {summary.text}
            </p>
          )}
          {rec.summary_text && <Markdown text={rec.summary_text} />}
          {!rec.summary_text && !summary && !(canSum && offline) && (
            <p className="soft">
              {service ? (
                "The text goes to your AI service when you press Summarize."
              ) : (
                <>
                  To get a summary here, set up an AI service in <Link to="/settings">Settings</Link>.
                </>
              )}
            </p>
          )}
        </section>
      )}

      <section className="mt-8">
        <div className="head mb-2">
          <h2>What was said</h2>
          {writing ? (
            <Button onClick={() => void act(() => commands.recordingCancelJob(id))}>Stop</Button>
          ) : (
            <Button onClick={() => void act(() => commands.recordingTranscribe(id, null))}>{transcript?.bad ? "Try again" : segments.length ? "Write it down again" : "Write it down"}</Button>
          )}
        </div>
        {writing && <Progress value={progressOf(rec.transcript) ?? 0} label="Writing down this meeting" />}
        {transcript && (
          <p role="status" className={transcript.bad ? "alert" : "small soft mt-2"}>
            {transcript.text}
          </p>
        )}
        {segments.length === 0 && !transcript && <p className="soft">{rec.transcript === "Done" ? "Nobody said anything in this recording." : "Not written down yet."}</p>}
        <ol>
          {segments.map((s, i) => (
            <li key={`${s.start_ms}-${i}`} aria-current={i === said ? "true" : undefined} className="turn">
              <div>
                <p>{speakers[s.speaker]}</p>
                <Action className="num" aria-label={`Play from ${span(s.start_ms)}`} onClick={() => playFrom(s.start_ms)}>
                  {span(s.start_ms)}
                </Action>
              </div>
              <p>{s.text}</p>
            </li>
          ))}
        </ol>
      </section>

      <p className="mt-10">
        <Action
          className="alert"
          onClick={() =>
            void act(async () => {
              stop();
              await commands.recordingDelete(id);
              toast.push(`Deleted ${recordingTitle(rec)}.`);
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
