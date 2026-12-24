import { useState } from "react";
import { Link, useNavigate } from "react-router";
import { commands, events } from "@/lib/bindings";
import type { DeviceInfo, DeviceKey, RecordingState } from "@/lib/bindings";
import { clock } from "@/lib/format";
import { errorMessage } from "@/lib/platform";
import { Button, Field, Select, useToast } from "@/dashboard/components/ui";
import { useEvent, useLoad } from "@/dashboard/hooks";

const NONE = "__none__";

function LevelMeter({ label, level }: { label: string; level: number | null }) {
  const pct = level === null ? 0 : Math.min(100, Math.round(Math.sqrt(Math.max(0, level)) * 100));
  return (
    <div>
      <p className="small soft mb-2">
        {label}
        {level === null && ", off"}
      </p>
      <div role="meter" aria-label={`${label} level`} aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct} className="bar">
        <i style={{ width: `${pct}%` }} />
      </div>
    </div>
  );
}

function pickDefault(list: DeviceInfo[]): string {
  return (list.find((d) => d.is_default) ?? list[0])?.key ?? NONE;
}

function SourcePicker({ label, devices, value, onChange, disabled }: { label: string; devices: DeviceInfo[]; value: string; onChange: (v: string) => void; disabled: boolean }) {
  return (
    <Field label={label}>
      <Select value={value} onChange={(e) => onChange(e.target.value)} disabled={disabled} className="w-full">
        {devices.map((d) => (
          <option key={d.key} value={d.key}>
            {d.name}
            {d.is_default ? " (default)" : ""}
          </option>
        ))}
        <option value={NONE}>None</option>
      </Select>
    </Field>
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
    <>
      <p className="small">
        <Link to="/meetings">Meetings</Link>
      </p>
      <div className="head mt-2">
        <h1>Record a meeting</h1>
        <p role="status" className="small soft">
          {recording ? (paused ? "Paused" : "Recording") : "Ready"}
        </p>
      </div>
      <p role="timer" aria-label="Recorded time" className="clock">
        {clock(elapsed, true)}
      </p>
      <div className="my-8 grid gap-5">
        <LevelMeter label="You, from the microphone" level={recording ? levels.l : toKey(micValue) ? 0 : null} />
        <LevelMeter label="Everyone else, from the computer" level={recording ? levels.r : toKey(loopValue) ? 0 : null} />
      </div>
      <div className="acts">
        {recording ? (
          <>
            <Button variant="main" big onClick={stop} disabled={busy}>
              Stop and save
            </Button>
            <Button big onClick={paused ? resume : pause} disabled={busy}>
              {paused ? "Carry on" : "Pause"}
            </Button>
          </>
        ) : (
          <Button variant="main" big onClick={start} disabled={busy || !sources}>
            Start recording
          </Button>
        )}
      </div>
      <div className="mt-10 grid gap-5 sm:grid-cols-2">
        <SourcePicker label="Microphone" devices={mics} value={micValue} onChange={setMic} disabled={recording} />
        <SourcePicker label="Computer sound" devices={loops} value={loopValue} onChange={setLoop} disabled={recording} />
        <p className="small soft sm:col-span-2">These can't change once recording starts. You are kept on the left channel and everyone else on the right.</p>
      </div>
    </>
  );
}
