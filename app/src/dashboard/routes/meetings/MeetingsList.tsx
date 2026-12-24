import { Link, useNavigate } from "react-router";
import { FileAudio, Mic, Plus, Upload } from "lucide-react";
import { commands } from "@/lib/bindings";
import type { JobState, Recording } from "@/lib/bindings";
import { clock, dayLabel, jobLabel, timeOfDay } from "@/lib/format";
import { errorMessage, pickFile } from "@/lib/platform";
import { Badge, Button, Empty, PageHeader, useToast } from "@/dashboard/components/ui";
import { useLoad } from "@/dashboard/hooks";

export function jobTone(s: JobState): "accent" | "muted" | "warn" | "danger" {
  if (s === "Done") return "accent";
  if (s === "Idle") return "muted";
  if (typeof s === "object" && s.Failed) return "danger";
  return "warn";
}

export function recordingTitle(r: Recording): string {
  return r.title?.trim() || "Untitled meeting";
}

export function MeetingsListPage() {
  const { data, error, reload } = useLoad(() => commands.recordingsList());
  const toast = useToast();
  const navigate = useNavigate();

  const importFile = async () => {
    const path = await pickFile("Import recording", ["wav", "mp3", "m4a", "mp4", "aac", "ogg", "oga", "flac"]);
    if (!path) return;
    try {
      const rec = await commands.recordingImport(path);
      toast.push(`Imported ${recordingTitle(rec)}`);
      await reload();
    } catch (e) {
      toast.push(`Import failed: ${errorMessage(e)}`, { tone: "error" });
    }
  };

  return (
    <div className="enter">
      <PageHeader
        eyebrow="Meeting mode"
        title="Meetings"
        lead="Long recordings of your mic and system audio, transcribed on this machine and summarized on request."
        actions={
          <>
            <Button onClick={importFile}>
              <Upload size={15} /> Import
            </Button>
            <Button variant="primary" onClick={() => navigate("/meetings/record")}>
              <Plus size={15} /> New recording
            </Button>
          </>
        }
      />
      {error && <p className="mb-4 text-sm text-danger">{error}</p>}
      {data && data.length === 0 && (
        <Empty title="No recordings yet">Start a recording to capture both sides of a call. Mic goes on the left channel, system audio on the right.</Empty>
      )}
      {data && data.length > 0 && (
        <ul className="panel divide-y divide-line overflow-hidden">
          {data.map((r) => (
            <li key={r.id}>
              <Link to={`/meetings/${r.id}`} className="flex items-center gap-5 px-5 py-4 transition-colors hover:bg-secondary/60">
                <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg border border-line bg-secondary text-muted">
                  {r.sources.includes("Loopback") ? <FileAudio size={17} strokeWidth={1.75} /> : <Mic size={17} strokeWidth={1.75} />}
                </span>
                <div className="min-w-0 flex-1">
                  <p className={`truncate font-medium ${r.title ? "" : "text-muted"}`}>{recordingTitle(r)}</p>
                  <p className="mt-1 font-mono text-xs text-muted">
                    {dayLabel(r.created_at)} · {timeOfDay(r.created_at)} · {r.sources.map((s) => (s === "Mic" ? "mic" : "system")).join(" + ")}
                  </p>
                </div>
                <div className="hidden items-center gap-2 sm:flex">
                  {r.imported_from_v1 && <Badge tone="muted">v1</Badge>}
                  <Badge tone={jobTone(r.transcript)}>transcript {jobLabel(r.transcript)}</Badge>
                  <Badge tone={jobTone(r.summary)}>summary {jobLabel(r.summary)}</Badge>
                </div>
                <span className="w-16 text-right font-mono text-sm tabular-nums">{clock(r.duration_ms)}</span>
              </Link>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
