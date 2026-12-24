import { useState } from "react";
import { Link, useNavigate } from "react-router";
import { commands, events } from "@/lib/bindings";
import type { DeviceInfo, DeviceKey, MeetingEvent } from "@/lib/bindings";
import { clock, levelToAmp } from "@/lib/format";
import { errorMessage } from "@/lib/platform";
import { Button, Field, Select, useToast } from "@/dashboard/components/ui";
import { useEvent, useLoad } from "@/dashboard/hooks";
import { useSettings } from "@/dashboard/settings";
import { LiveStrip } from "@/dashboard/routes/meetings/Strip";
import { live, stopped } from "@/dashboard/routes/meetings/news";

const NONE = "__none__";

/** The first of `wanted` that is plugged in, else the computer's default. */
function pick(devices: DeviceInfo[], ...wanted: (DeviceKey | null | undefined)[]): string {
  const there = wanted.find((key) => devices.some((d) => d.key === key));
  return there ?? (devices.find((d) => d.is_default) ?? devices[0])?.key ?? NONE;
}

const keyOf = (v: string): DeviceKey | null => (v === NONE ? null : v);

function SourcePicker({ label, devices, value, onChange }: { label: string; devices: DeviceInfo[]; value: string; onChange: (v: string) => void }) {
  return (
    <Field label={label}>
      <Select value={value} onChange={(e) => onChange(e.target.value)} className="w-full">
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

/** One side of the call: its name, its light, and its loudness for a screen reader. */
function Side({ name, level, flip, warn }: { name: string; level: number | null; flip?: boolean; warn?: string }) {
  const label = level === null ? `${name}, not recorded` : name;
  const words = warn ? (
    <p role="alert" className="small alert">
      {warn}
    </p>
  ) : (
    <p className="small soft">{label}</p>
  );
  return (
    <div>
      {!flip && words}
      <div role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(levelToAmp(level) * 100)}>
        <LiveStrip level={level ?? 0} flip={flip} />
      </div>
      {flip && words}
    </div>
  );
}

export function MeetingRecorderPage() {
  const navigate = useNavigate();
  const toast = useToast();
  const { settings } = useSettings();
  const { data: sources, error } = useLoad(() => commands.meetingSources());
  const mics = sources?.filter((d) => d.kind === "Mic") ?? [];
  const loops = sources?.filter((d) => d.kind === "Loopback") ?? [];
  const [picked, setPicked] = useState<{ mic?: string; loop?: string }>({});
  const mic = picked.mic ?? pick(mics, settings?.meetings.mic, settings?.audio.input);
  const loop = picked.loop ?? pick(loops, settings?.meetings.loopback);
  /** The newest news of the recording. It can have started before this page was opened. */
  const [now, setNow] = useState<MeetingEvent | null>(null);
  const [started, setStarted] = useState(false);
  const [busy, setBusy] = useState(false);

  useEvent(events.meetingEvent, (e) => {
    if (e.state === "Finished") {
      if (now?.id === e.id && !busy) navigate(`/meetings/${e.id}`);
    } else if (live(e.state) || now?.id === e.id) setNow(e);
  });

  const run = async (fn: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await fn();
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    } finally {
      setBusy(false);
    }
  };

  const start = () =>
    run(async () => {
      const [l, r] = [keyOf(mic), keyOf(loop)];
      if (!l && !r) throw new Error("Pick a microphone or the computer sound first.");
      const id = await commands.meetingStart(l, r);
      setStarted(true);
      setNow({ id, state: "Recording", elapsed_ms: 0, level_l: l ? 0 : null, level_r: r ? 0 : null } as MeetingEvent);
    });
  const turn = (state: "Recording" | "Paused") =>
    run(async () => {
      await (state === "Paused" ? commands.meetingPause() : commands.meetingResume());
      setNow((n) => n && { ...n, state });
    });
  const stop = () => run(async () => navigate(`/meetings/${(await commands.meetingStop()).id}`));

  const over = now && stopped(now);
  const recording = now !== null && !over;
  const paused = now?.state === "Paused";
  const quiet = recording && (now as MeetingEvent & { call_quiet?: boolean }).call_quiet;
  const micName = started && mics.find((d) => d.key === mic)?.name;

  return (
    <>
      <p className="small">
        <Link to="/meetings">Meetings</Link>
      </p>
      <div className="head mt-2 mb-3">
        <h1>Record a meeting</h1>
        <p role="status" className="small soft">
          {recording ? (paused ? "Paused" : "Recording") : ""}
        </p>
      </div>
      {error && <p role="alert" className="alert mb-4">{error}</p>}
      {(recording || over) && (
        <p role="timer" aria-label="Recorded time" className="clock">
          {clock(now.elapsed_ms, true)}
        </p>
      )}
      {over && (
        <div role="alert" className="note bad mt-6">
          <p className="take-text">{over.says}</p>
          <p>{over.kept}</p>
          <p>
            <Link to={`/meetings/${now.id}`}>Open what was kept</Link>
          </p>
        </div>
      )}
      {recording && (
        <>
          <div className="my-6">
            <Side name={`You, ${micName || "from the microphone"}`} level={now.level_l} />
            <Side
              name="Everyone else, from the computer"
              level={now.level_r}
              flip
              warn={quiet ? "No sound from the call for a minute. Is it playing through these speakers?" : undefined}
            />
          </div>
          <div className="acts">
            <Button variant="main" big onClick={() => void stop()} disabled={busy}>
              Stop and write it down
            </Button>
            <Button big onClick={() => void turn(paused ? "Recording" : "Paused")} disabled={busy}>
              {paused ? "Carry on" : "Pause"}
            </Button>
          </div>
        </>
      )}
      {!now && (
        <>
          <p className="soft mb-6 max-w-[52ch]">Your microphone and what the computer plays are recorded side by side, and stay on this computer. Tell people you're recording.</p>
          <div className="mb-6 grid gap-5 sm:grid-cols-2">
            <SourcePicker label="Microphone" devices={mics} value={mic} onChange={(v) => setPicked({ ...picked, mic: v })} />
            <SourcePicker label="Computer sound" devices={loops} value={loop} onChange={(v) => setPicked({ ...picked, loop: v })} />
          </div>
          <div className="acts">
            <Button variant="main" big onClick={() => void start()} disabled={busy || !sources || !settings}>
              Start recording
            </Button>
          </div>
        </>
      )}
    </>
  );
}
