import { Link } from "react-router";
import { commands, events } from "@/lib/bindings";
import type { Recording } from "@/lib/bindings";
import { dayLabel, lasted, timeOfDay } from "@/lib/format";
import { errorMessage, pickFile } from "@/lib/platform";
import { Button, Empty, Progress, useToast } from "@/dashboard/components/ui";
import { Light } from "@/dashboard/components/Light";
import { useEvent, useLoad } from "@/dashboard/hooks";
import { busy, cutShort, jobNews, live, progressOf, recordingTitle } from "@/dashboard/routes/meetings/news";

export function MeetingsListPage() {
  const { data, error, reload, setData } = useLoad(() => commands.recordingsList());
  const toast = useToast();

  const change = (id: number, next: Partial<Recording>) => setData((list) => list?.map((r) => (r.id === id ? { ...r, ...next } : r)));
  useEvent(events.jobEvent, (e) => {
    change(e.id, { [e.kind === "Transcribe" ? "transcript" : "summary"]: e.state });
    // A finished one can bring a title.
    if (e.state === "Done") void reload();
  });
  useEvent(events.meetingEvent, (e) => {
    if (live(e.state) !== (data?.some((r) => r.id === e.id && live(r.state)) ?? false)) void reload();
  });

  const attempt = async (fn: () => Promise<unknown>, failed = "") => {
    try {
      await fn();
      await reload();
    } catch (e) {
      toast.push(failed + errorMessage(e), { tone: "error" });
    }
  };

  const importFile = async () => {
    const path = await pickFile("Open an audio file", ["wav", "mp3", "m4a", "mp4", "aac", "ogg", "oga", "flac"]);
    if (path) await attempt(async () => toast.push(`Added ${recordingTitle(await commands.recordingImport(path))}.`), "That file couldn't be opened: ");
  };

  return (
    <>
      <h1 className="sr-only">Meetings</h1>
      <div className="acts mb-6">
        <Link to="/meetings/record" className="btn main">
          Record a meeting
        </Link>
        <Button onClick={() => void importFile()}>Open an audio file</Button>
      </div>
      {error && <p role="alert" className="alert mb-4">{error}</p>}
      {data?.length === 0 && (
        <Empty title="No meetings yet.">
          Record a call and VoiceFlow writes down both sides: your microphone and whatever the computer plays. Nothing joins the call, so tell people you're recording.
        </Empty>
      )}
      {data && data.length > 0 && (
        <ul className="rows mb-8">
          {data.map((r) => (
            <Row
              key={r.id}
              r={r}
              onStop={() => attempt(() => commands.recordingCancelJob(r.id))}
              onRetry={() => attempt(() => commands.recordingTranscribe(r.id, null))}
            />
          ))}
        </ul>
      )}
      <Light scene="meetings" className="light fill" />
    </>
  );
}

function Row({ r, onStop, onRetry }: { r: Recording; onStop: () => void; onRetry: () => void }) {
  const name = recordingTitle(r);
  const now = live(r.state);
  const sides = r.sources.includes("Loopback") ? (r.sources.includes("Mic") ? "" : ", computer sound only") : r.sources.includes("Mic") ? ", microphone only" : "";
  const news = [jobNews(r.transcript, "transcript"), jobNews(r.summary, "summary")].filter((n) => n !== null);
  const short = cutShort(r.state);
  const writing = busy(r.transcript);
  return (
    <li>
      <div className="min-w-0">
        <Link to={now ? "/meetings/record" : `/meetings/${r.id}`} className="t wrap-anywhere">
          {name}
        </Link>
        <p className="small soft">
          {dayLabel(r.created_at)}, {timeOfDay(r.created_at)}
          {sides}
          {r.imported_from_v1 && ", from VoiceFlow 1"}
        </p>
        {short && <p className="small">{short}</p>}
        {news.map((n) => (
          <p key={n.text} className={`small ${n.bad ? "alert" : "soft"}`}>
            {n.text}
          </p>
        ))}
        {writing && (
          <div className="mt-2">
            <Progress value={progressOf(r.transcript) ?? 0} label={`Writing down ${name}`} />
          </div>
        )}
      </div>
      <div className="acts justify-end">
        <span className="small soft num">{now ? (r.state === "Paused" ? "Paused" : "Recording now") : lasted(r.duration_ms)}</span>
        {writing && (
          <Button aria-label={`Stop writing down ${name}`} onClick={onStop}>
            Stop
          </Button>
        )}
        {jobNews(r.transcript, "transcript")?.bad && (
          <Button aria-label={`Try ${name} again`} onClick={onRetry}>
            Try again
          </Button>
        )}
      </div>
    </li>
  );
}
