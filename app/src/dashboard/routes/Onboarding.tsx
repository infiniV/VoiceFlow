import { useEffect, useMemo, useState } from "react";
import { useNavigate, useSearchParams } from "react-router";
import { commands, events } from "@/lib/bindings";
import type { Chord, Key, ModelRow_Serialize } from "@/lib/bindings";
import { bytes, chordLabel, percent } from "@/lib/format";
import { copyText, errorMessage } from "@/lib/platform";
import { levelToAmp } from "@/overlay/view";
import { Button, Field, Keys, Logo, Progress, Select, useToast } from "@/dashboard/components/ui";
import { useEvent, useLoad } from "@/dashboard/hooks";
import { useSettings } from "@/dashboard/settings";
import { Light } from "@/dashboard/components/Light";
import { ChordInput } from "@/dashboard/components/ChordInput";
import { Snippet } from "@/dashboard/components/Snippet";

const STEPS = ["Welcome", "Microphone", "Speech model", "Key", "Done"] as const;
const HEARD = 0.25;

function clampStep(raw: string | null): number {
  const n = Number(raw);
  return Number.isInteger(n) && n >= 0 && n < STEPS.length ? n : 0;
}

export function OnboardingPage() {
  const [params] = useSearchParams();
  const [step, setStep] = useState(() => clampStep(params.get("step")));
  const { settings, save } = useSettings();
  const navigate = useNavigate();
  const toast = useToast();
  const models = useLoad(() => commands.listModels());
  const devices = useLoad(() => commands.listDevices());
  const [chosen, setChosen] = useState<string | null>(null);

  useEvent(events.modelEvent, ({ id, status }) => {
    models.setData((rows) => rows?.map((r) => (r.spec.id === id ? { ...r, status } : r)));
  });

  const stt = useMemo(() => (models.data ?? []).filter((m) => m.spec.family !== "Vad" && m.spec.family !== "Diarization"), [models.data]);
  const recommended = stt.find((m) => m.spec.role === "Default") ?? stt[0];
  const picked = stt.find((m) => m.spec.id === chosen) ?? recommended;

  const finish = async () => {
    const saved = await save({ general: { onboarding_done: true } });
    if (saved) navigate("/", { replace: true });
  };

  const download = async (row: ModelRow_Serialize) => {
    try {
      if (row.status !== "Ready") await commands.downloadModel(row.spec.id);
      await commands.selectModel(row.spec.id);
      setChosen(row.spec.id);
    } catch (e) {
      toast.push(`Could not start the download: ${errorMessage(e)}`, { tone: "error" });
    }
  };

  const micName = settings?.audio.input ? (devices.data?.find((d) => d.key === settings.audio.input)?.name ?? settings.audio.input) : "System default";

  return (
    <div className="ob">
      <div className="sky" />
      <header>
        <Logo />
        <ol aria-label="Setup steps">
          {STEPS.map((label, i) => (
            <li key={label} aria-current={i === step ? "step" : undefined} className={i === step ? "small soft" : "sr-only"}>
              {label}, {i + 1} of {STEPS.length}
            </li>
          ))}
        </ol>
      </header>
      <main key={step}>
        {step === 0 && (
          <>
            <h1 className="hero">Hold a key. Speak. Release.</h1>
            <p className="lead">Your words appear wherever your cursor is, written down while you are still talking. Everything stays on this machine.</p>
          </>
        )}
        {step === 1 && <MicStep devices={devices.data ?? []} input={settings?.audio.input ?? null} onInput={(input) => void save({ audio: { input } })} />}
        {step === 2 && <ModelStep rows={stt} picked={picked} onPick={(id) => setChosen(id)} onDownload={download} />}
        {step === 3 && <HotkeyStep chord={settings?.hotkeys.hold ?? null} onChord={(hold) => save({ hotkeys: { hold } })} />}
        {step === 4 && (
          <>
            <h1 className="hero">You're ready to dictate.</h1>
            <p className="lead">Hold your key in any app, speak, let go. The text lands at your cursor. For a long one, tap the key to start and tap it again to finish.</p>
            <dl className="rows-dl">
              {[
                ["Speech model", picked ? `${picked.spec.name}${picked.status === "Ready" ? "" : ", still downloading"}` : "Not chosen"],
                ["Key", <Keys key="k" chord={settings?.hotkeys.hold} />],
                ["Microphone", micName],
              ].map(([k, v]) => (
                <div key={String(k)}>
                  <dt className="soft">{k}</dt>
                  <dd>{v}</dd>
                </div>
              ))}
            </dl>
          </>
        )}
        <div className="acts">
          {step < STEPS.length - 1 ? (
            <Button variant="main" big onClick={() => setStep((s) => s + 1)}>
              {step === 0 ? "Set it up" : "Continue"}
            </Button>
          ) : (
            <Button variant="main" big onClick={() => void finish()}>
              Open VoiceFlow
            </Button>
          )}
          {step > 0 && (
            <Button big onClick={() => setStep((s) => s - 1)}>
              Back
            </Button>
          )}
        </div>
      </main>
      <Light scene="onboarding" className="light fill" />
    </div>
  );
}

function MicStep({ devices, input, onInput }: { devices: { key: string; name: string; is_default: boolean }[]; input: string | null; onInput: (key: string | null) => void }) {
  const [amp, setAmp] = useState(0);
  const [heard, setHeard] = useState(false);
  useEffect(() => {
    void commands.micTest(true).catch(() => {});
    return () => {
      void commands.micTest(false).catch(() => {});
    };
  }, []);
  useEvent(events.levelEvent, ({ rms }) => {
    const a = levelToAmp(rms);
    setAmp(a);
    if (a >= HEARD) setHeard(true);
  });
  return (
    <>
      <h1 className="hero">Say something.</h1>
      <p className="lead">Pick the microphone you talk into. The bar moves when it hears you.</p>
      <Field label="Microphone" className="max-w-md">
        <Select value={input ?? ""} onChange={(e) => onInput(e.target.value || null)} className="w-full">
          <option value="">Same as the system</option>
          {devices.map((d) => (
            <option key={d.key} value={d.key}>
              {d.name}
              {d.is_default ? " (default)" : ""}
            </option>
          ))}
        </Select>
      </Field>
      <div className="grid max-w-md gap-2">
        <div role="meter" aria-label="Microphone level" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(amp * 100)} className="bar">
          <i style={{ width: `${Math.round(amp * 100)}%` }} />
        </div>
        <p role="status" className={heard ? "small" : "small soft"}>
          {heard ? "It hears you." : "Waiting for sound…"}
        </p>
      </div>
    </>
  );
}

function ModelStep({
  rows,
  picked,
  onPick,
  onDownload,
}: {
  rows: ModelRow_Serialize[];
  picked: ModelRow_Serialize | undefined;
  onPick: (id: string) => void;
  onDownload: (row: ModelRow_Serialize) => void;
}) {
  return (
    <>
      <h1 className="hero">Choose how VoiceFlow listens.</h1>
      <p className="lead">The speech model runs on your computer. The download carries on in the background, so you can continue right away.</p>
      <ul className="rows -mx-1 max-h-72 overflow-y-auto px-1" role="radiogroup" aria-label="Speech model">
        {rows.map((row) => {
          const active = picked?.spec.id === row.spec.id;
          const dl = typeof row.status === "object" ? row.status.Downloading : undefined;
          const failed = typeof row.status === "object" ? row.status.Failed : undefined;
          return (
            <li key={row.spec.id}>
              <label className="flex min-w-0 items-start gap-4">
                <input type="radio" name="model" checked={active} onChange={() => onPick(row.spec.id)} className="pick" />
                <span className="min-w-0">
                  <span className="block">{row.spec.name}</span>
                  <span className="small soft block wrap-anywhere">
                    {[row.spec.role === "Default" && "Recommended", bytes(row.spec.bytes), row.spec.languages.join(", ") || "any language"].filter(Boolean).join(", ")}
                  </span>
                </span>
              </label>
              {row.status === "Ready" ? (
                <span className="small soft">Ready</span>
              ) : dl ? (
                <span className="small soft num">{percent(dl.done, dl.total)}%</span>
              ) : (
                active && <Button onClick={() => onDownload(row)}>{failed ? "Try again" : "Download"}</Button>
              )}
              {dl && (
                <div className="wide mt-2">
                  <Progress value={percent(dl.done, dl.total)} label={`${row.spec.name} download`} />
                </div>
              )}
              {failed && <p className="wide small alert">The download failed: {failed.error}</p>}
            </li>
          );
        })}
      </ul>
    </>
  );
}

const MODIFIERS = new Set<Key>(["Ctrl", "Shift", "Alt", "Super", "Fn"]);

function HotkeyStep({ chord, onChord }: { chord: Key[] | null; onChord: (c: Chord | null) => Promise<unknown> }) {
  const [ok, setOk] = useState(false);
  const report = useLoad(() => commands.getCapabilities());
  useEvent(events.capabilitiesEvent, (r) => report.setData(r));
  const toast = useToast();
  // Passes only when the real global hotkey starts a recording; a keypress inside this window proves nothing. The
  // test recording is cancelled so nothing is transcribed or pasted.
  useEvent(events.phaseEvent, (p) => {
    if (typeof p === "object" && p.Recording) {
      setOk(true);
      void commands.dictationCancel().catch(() => {});
    }
  });
  const copy = async (text: string) => {
    try {
      await copyText(text);
      toast.push("Copied");
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };
  // The report rebuilds the bind snippet from the saved chord.
  const change = async (c: Chord | null) => {
    await onChord(c);
    void report.reload();
  };
  const row = report.data?.rows.find((r) => r.capability.toLowerCase() === "hotkey");
  const snippet = row?.fix?.Snippet;
  const session = report.data?.caps.session;
  const hyprland = typeof session === "object" && session !== null && "Wayland" in session && session.Wayland?.compositor === "Hyprland";
  const modifierOnly = !!chord?.length && chord.every((k) => MODIFIERS.has(k));
  return (
    <>
      <h1 className="hero">Hold your key.</h1>
      <p className="lead">Switch to any other app, then press and hold it there. This step passes when VoiceFlow starts listening.</p>
      <div>
        <ChordInput label="Dictation key" value={chord} onChange={(c) => void change(c)} />
        <p role="status" className={ok ? "mt-3" : "soft mt-3"}>
          {ok ? "VoiceFlow heard your key." : `Waiting for ${chordLabel(chord)}…`}
        </p>
      </div>
      {hyprland && modifierOnly && (
        <p data-testid="chord-advice" className="small soft max-w-[60ch]">
          On Hyprland a modifier-only hold like {chordLabel(chord)} can lose its release and act like a toggle. A chord with a normal key, like Ctrl+Space or F9, holds reliably.
        </p>
      )}
      {snippet && (
        <div className="note">
          <p>{row?.why}</p>
          <p className="small soft">{snippet.label}</p>
          <Snippet text={snippet.text} label={snippet.label} onCopy={(t) => void copy(t)} />
        </div>
      )}
    </>
  );
}
