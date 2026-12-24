import { Link } from "react-router";
import { commands } from "@/lib/bindings";
import type { JobState, Recording } from "@/lib/bindings";
import { clock, dayLabel, timeOfDay } from "@/lib/format";
import { errorMessage, pickFile } from "@/lib/platform";
import { Button, Empty, useToast } from "@/dashboard/components/ui";
import { Light } from "@/dashboard/components/Light";
import { useLoad } from "@/dashboard/hooks";

/** What a job is doing, when that is news. Done and never asked for are not. */
export function jobNews(s: JobState, name: string): { text: string; bad: boolean } | null {
  if (s === "Queued") return { text: `${name} is waiting its turn`, bad: false };
  if (typeof s !== "object") return null;
  if (s.Failed) return { text: `${name} failed: ${s.Failed.error}`, bad: true };
  const progress = s.Running?.progress;
  return { text: `${name} in progress${progress == null ? "" : `, ${Math.round(progress * 100)}%`}`, bad: false };
}

export function recordingTitle(r: Recording): string {
  return r.title?.trim() || "Untitled meeting";
}

export function MeetingsListPage() {
  const { data, error, reload } = useLoad(() => commands.recordingsList());
  const toast = useToast();

  const importFile = async () => {
    const path = await pickFile("Import recording", ["wav", "mp3", "m4a", "mp4", "aac", "ogg", "oga", "flac"]);
    if (!path) return;
    try {
      const rec = await commands.recordingImport(path);
      toast.push(`Added ${recordingTitle(rec)}`);
      await reload();
    } catch (e) {
      toast.push(`That file couldn't be opened: ${errorMessage(e)}`, { tone: "error" });
    }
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
          {data.map((r) => {
            const sources = r.sources.includes("Loopback") ? (r.sources.includes("Mic") ? "" : ", computer sound only") : ", microphone only";
            const news = [jobNews(r.transcript, "Transcript"), jobNews(r.summary, "Summary")].filter((n) => n !== null);
            return (
              <li key={r.id}>
                <div className="min-w-0">
                  <Link to={`/meetings/${r.id}`} className="t wrap-anywhere">
                    {recordingTitle(r)}
                  </Link>
                  <p className="small soft">
                    {dayLabel(r.created_at)}, {timeOfDay(r.created_at)}
                    {sources}
                    {r.imported_from_v1 && ", from VoiceFlow 1"}
                  </p>
                  {news.map((n) => (
                    <p key={n.text} className={`small ${n.bad ? "alert" : "soft"}`}>
                      {n.text}
                    </p>
                  ))}
                </div>
                <span className="small soft num">{clock(r.duration_ms)}</span>
              </li>
            );
          })}
        </ul>
      )}
      <Light scene="meetings" className="light fill" />
    </>
  );
}
