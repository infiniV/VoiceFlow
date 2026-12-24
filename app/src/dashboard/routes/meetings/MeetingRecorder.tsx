import { useState } from "react";
import { useNavigate } from "react-router";
import { ArrowLeft, Pause, Play, Square } from "lucide-react";
import { commands, events } from "@/lib/bindings";
import type { DeviceInfo, DeviceKey, RecordingState } from "@/lib/bindings";
import { clock } from "@/lib/format";
import { errorMessage } from "@/lib/platform";
import { Button, Panel, Select, useToast } from "@/dashboard/components/ui";
import { useEvent, useLoad } from "@/dashboard/hooks";

const NONE = "__none__";

function LevelMeter({ label, side, level }: { label: string; side: string; level: number | null }) {
  const absent = level === null;
  const pct = absent ? 0 : Math.min(100, Math.round(Math.sqrt(Math.max(0, level)) * 100));
  return (
    <div className={absent ? "opacity-40" : ""}>
      <div className="mb-2 flex items-baseline justify-between">
        <span className="eyebrow">{label}</span>
        <span className="font-mono text-xs text-muted">{absent ? "off" : side}</span>
      </div>
      <div role="meter" aria-label={`${label} level`} aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct} className="h-2 overflow-hidden rounded-full bg-fg/10">
        <div className="h-full rounded-full bg-accent transition-[width] duration-100" style={{ width: `${pct}%` }} />
      </div>
    </div>
  );
}

function pickDefault(list: DeviceInfo[]): string {
  return (list.find((d) => d.is_default) ?? list[0])?.key ?? NONE;
}

function SourcePicker({ label, devices, value, onChange, disabled }: { label: string; devices: DeviceInfo[]; value: string; onChange: (v: string) => void; disabled: boolean }) {
  return (
    <label className="flex flex-col gap-2">
      <span className="eyebrow">{label}</span>
      <Select aria-label={label} value={value} onChange={(e) => onChange(e.target.value)} disabled={disabled}>
        {devices.map((d) => (
          <option key={d.key} value={d.key}>
            {d.name}
            {d.is_default ? " (default)" : ""}
          </option>
        ))}
        <option value={NONE}>None</option>
      </Select>
    </label>
  );
}

export function MeetingRecorderPage() {
  const navigate = useNavigate();
  const toast = useToast();
  const { data: sources } = useLoad(() => commands.meetingSources());
  const mics = sources?.filter((d) => d.kind === "Mic") ?? [];
  const loops = sources?.filter((d) => d.kind === "Loopback") ?? [];
  const [mic, setMic] = useState<string | null>(null);
  const [loop, setLoop] = useState<string | null>(null);
  const micValue = mic ?? pickDefault(mics);
  const loopValue = loop ?? pickDefault(loops);
  const [active, setActive] = useState<number | null>(null);
  const [state, setState] = useState<RecordingState | null>(null);
  const [elapsed, setElapsed] = useState(0);
  const [levels, setLevels] = useState<{ l: number | null; r: number | null }>({ l: null, r: null });
  const [busy, setBusy] = useState(false);

  useEvent(events.meetingEvent, (e) => {
    if (active !== null && e.id !== active) return;
    setState(e.state);
    setElapsed(e.elapsed_ms);
    setLevels({ l: e.level_l, r: e.level_r });
  });

  const run = async (fn: () => Promise<void>) => {
    setBusy(true);
    try {
      await fn();
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    } finally {
      setBusy(false);
    }
  };

  const toKey = (v: string): DeviceKey | null => (v === NONE ? null : v);

  const start = () =>
    run(async () => {
      const m = toKey(micValue);
      const l = toKey(loopValue);
      if (!m && !l) throw new Error("Pick at least one source");
      const id = await commands.meetingStart(m, l);
      setActive(id);
      setState("Recording");
      setElapsed(0);
      setLevels({ l: m ? 0 : null, r: l ? 0 : null });
    });

  const pause = () =>
    run(async () => {
      await commands.meetingPause();
      setState("Paused");
    });

  const resume = () =>
    run(async () => {
      await commands.meetingResume();
      setState("Recording");
    });

  const stop = () =>
    run(async () => {
      const rec = await commands.meetingStop();
      navigate(`/meetings/${rec.id}`);
    });

  const recording = active !== null;
  const paused = state === "Paused";

  return (
    <div className="enter">
      <button type="button" onClick={() => navigate("/meetings")} className="mb-8 inline-flex items-center gap-2 text-sm text-muted hover:text-fg">
        <ArrowLeft size={15} /> Meetings
      </button>
      <Panel className="bg-dots px-8 py-10">
        <div className="flex items-center gap-3">
          <span className={`h-2.5 w-2.5 rounded-full ${recording ? (paused ? "bg-warn" : "pulse bg-rec") : "bg-fg/20"}`} />
          <span className="eyebrow">{recording ? (paused ? "Paused" : "Recording") : "Ready"}</span>
        </div>
        <p aria-label="Elapsed time" className="mt-6 font-display text-7xl leading-none font-medium tracking-tight tabular-nums md:text-[7rem]">
          {clock(elapsed, true)}
        </p>
        <div className="mt-10 grid gap-6 md:grid-cols-2">
          <LevelMeter label="Mic" side="L" level={recording ? levels.l : toKey(micValue) ? 0 : null} />
          <LevelMeter label="System" side="R" level={recording ? levels.r : toKey(loopValue) ? 0 : null} />
        </div>
      </Panel>

      <Panel className="mt-6 grid gap-5 px-6 py-6 md:grid-cols-2">
        <SourcePicker label="Microphone" devices={mics} value={micValue} onChange={setMic} disabled={recording} />
        <SourcePicker label="System audio" devices={loops} value={loopValue} onChange={setLoop} disabled={recording} />
        <p className="text-xs text-muted md:col-span-2">Sources are fixed once recording starts. Two sources record in stereo: mic on the left, system audio on the right.</p>
      </Panel>

      <div className="mt-8 flex items-center gap-3">
        {!recording && (
          <Button variant="primary" size="lg" onClick={start} disabled={busy || !sources}>
            <span className="h-2.5 w-2.5 rounded-full bg-rec" /> Start recording
          </Button>
        )}
        {recording && (
          <>
            {paused ? (
              <Button size="lg" onClick={resume} disabled={busy}>
                <Play size={16} /> Resume
              </Button>
            ) : (
              <Button size="lg" onClick={pause} disabled={busy}>
                <Pause size={16} /> Pause
              </Button>
            )}
            <Button variant="danger" size="lg" onClick={stop} disabled={busy}>
              <Square size={15} /> Stop and save
            </Button>
          </>
        )}
      </div>
    </div>
  );
}
