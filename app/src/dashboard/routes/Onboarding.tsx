import { useEffect, useMemo, useState } from "react";
import { useNavigate, useSearchParams } from "react-router";
import { ArrowLeft, ArrowRight, Check, Download, Keyboard, Lock, Mic } from "lucide-react";
import { commands, events } from "@/lib/bindings";
import type { Key, ModelRow_Serialize } from "@/lib/bindings";
import { bytes, chordLabel, keyLabel, percent } from "@/lib/format";
import { errorMessage } from "@/lib/platform";
import { levelToAmp } from "@/overlay/view";
import { Badge, Button, Progress, Select, useToast } from "@/dashboard/components/ui";
import { useEvent, useLoad } from "@/dashboard/hooks";
import { useSettings } from "@/dashboard/settings";

const STEPS = ["Welcome", "Mic test", "Model", "Hotkey test", "Done"] as const;
const BARS = 24;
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
    <div className="bg-dots flex min-h-full items-center justify-center px-6 py-12">
      <div className="w-full max-w-xl">
        <ol aria-label="Setup steps" className="mb-8 flex items-center justify-center gap-3">
          {STEPS.map((label, i) => (
            <li key={label} className="flex items-center gap-3">
              <span
                aria-current={i === step ? "step" : undefined}
                className={`flex items-center gap-2 font-mono text-[11px] tracking-wider uppercase ${i === step ? "text-fg" : i < step ? "text-accent" : "text-muted"}`}
              >
                <span className={`h-1.5 w-1.5 rounded-full ${i === step ? "bg-fg" : i < step ? "bg-accent" : "bg-fg/20"}`} />
                <span className="hidden sm:inline">{label}</span>
              </span>
              {i < STEPS.length - 1 && <span className="h-px w-4 bg-line" />}
            </li>
          ))}
        </ol>

        <section className="panel enter p-8 shadow-xl shadow-black/5" key={step}>
          {step === 0 && <Welcome />}
          {step === 1 && (
            <MicStep
              devices={devices.data ?? []}
              input={settings?.audio.input ?? null}
              onInput={(input) => void save({ audio: { input } })}
            />
          )}
          {step === 2 && <ModelStep rows={stt} picked={picked} onPick={(id) => setChosen(id)} onDownload={download} />}
          {step === 3 && <HotkeyStep chord={settings?.hotkeys.hold ?? null} />}
          {step === 4 && (
            <div>
              <p className="eyebrow mb-3">All set</p>
              <h1 className="font-display text-4xl leading-[1.05] font-medium tracking-tight">You're ready to dictate.</h1>
              <p className="mt-3 text-[15px] text-muted">Hold your hotkey in any app, speak, release. The text lands at your cursor.</p>
              <dl className="mt-8 divide-y divide-line rounded-lg border border-line">
                {[
                  ["Model", picked ? `${picked.spec.name}${picked.status === "Ready" ? "" : " (downloading)"}` : "Not chosen"],
                  ["Hotkey", chordLabel(settings?.hotkeys.hold)],
                  ["Microphone", micName],
                ].map(([k, v]) => (
                  <div key={k} className="flex items-center justify-between px-4 py-3">
                    <dt className="eyebrow">{k}</dt>
                    <dd className="text-sm">{v}</dd>
                  </div>
                ))}
              </dl>
            </div>
          )}

          <div className="mt-10 flex items-center justify-between">
            {step > 0 ? (
              <Button variant="ghost" onClick={() => setStep((s) => s - 1)}>
                <ArrowLeft size={16} /> Back
              </Button>
            ) : (
              <span />
            )}
            {step < STEPS.length - 1 ? (
              <Button variant="primary" onClick={() => setStep((s) => s + 1)}>
                {step === 0 ? "Get started" : "Continue"} <ArrowRight size={16} />
              </Button>
            ) : (
              <Button variant="primary" onClick={() => void finish()}>
                Open VoiceFlow <ArrowRight size={16} />
              </Button>
            )}
          </div>
        </section>
      </div>
    </div>
  );
}

function Welcome() {
  return (
    <div>
      <img src="/dark-logo.png" alt="" className="mb-8 hidden h-14 w-14 rounded-xl dark:block" />
      <img src="/light-logo.png" alt="" className="mb-8 h-14 w-14 rounded-xl dark:hidden" />
      <p className="eyebrow mb-3">Welcome to VoiceFlow</p>
      <h1 className="font-display text-4xl leading-[1.05] font-medium tracking-tight md:text-5xl">Hold a key. Speak. Release.</h1>
      <p className="mt-4 text-[15px] text-muted">Your words appear wherever your cursor is, transcribed while you are still talking.</p>
      <p className="mt-6 inline-flex items-center gap-2 font-mono text-xs text-accent">
        <Lock size={13} /> Everything stays on this machine
      </p>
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
  const lit = Math.round(amp * BARS);
  return (
    <div>
      <p className="eyebrow mb-3">Step 2 · Microphone</p>
      <h1 className="font-display text-3xl font-medium tracking-tight">Say something.</h1>
      <p className="mt-2 text-[15px] text-muted">Pick the mic you talk into. The meter moves when we hear you.</p>
      <label className="mt-6 block">
        <span className="eyebrow mb-2 block">Input device</span>
        <Select aria-label="Input device" className="w-full" value={input ?? ""} onChange={(e) => onInput(e.target.value || null)}>
          <option value="">System default</option>
          {devices.map((d) => (
            <option key={d.key} value={d.key}>
              {d.name}
              {d.is_default ? " (default)" : ""}
            </option>
          ))}
        </Select>
      </label>
      <div className="mt-6 flex items-center gap-4 rounded-lg border border-line bg-bg px-4 py-4">
        <Mic size={18} className={heard ? "text-accent" : "text-muted"} />
        <div role="meter" aria-label="Microphone level" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(amp * 100)} className="flex h-8 flex-1 items-center gap-[3px]">
          {Array.from({ length: BARS }, (_, i) => (
            <span
              key={i}
              className={`flex-1 rounded-full transition-[height,background-color] duration-75 ${i < lit ? "bg-accent" : "bg-fg/10"}`}
              style={{ height: i < lit ? `${40 + (i / BARS) * 60}%` : "30%" }}
            />
          ))}
        </div>
      </div>
      <p className={`mt-3 flex items-center gap-2 text-sm ${heard ? "text-accent" : "text-muted"}`}>
        {heard ? (
          <>
            <Check size={15} /> We hear you
          </>
        ) : (
          "Waiting for sound…"
        )}
      </p>
    </div>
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
    <div>
      <p className="eyebrow mb-3">Step 3 · Speech model</p>
      <h1 className="font-display text-3xl font-medium tracking-tight">Choose how VoiceFlow listens.</h1>
      <p className="mt-2 text-[15px] text-muted">The model runs on your computer. The download keeps going in the background, so you can continue right away.</p>
      <ul className="mt-6 max-h-72 space-y-2 overflow-y-auto pr-1">
        {rows.map((row) => {
          const active = picked?.spec.id === row.spec.id;
          const dl = typeof row.status === "object" ? row.status.Downloading : undefined;
          const failed = typeof row.status === "object" ? row.status.Failed : undefined;
          return (
            <li key={row.spec.id}>
              <div
                role="radio"
                aria-checked={active}
                tabIndex={0}
                onClick={() => onPick(row.spec.id)}
                onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && onPick(row.spec.id)}
                className={`cursor-pointer rounded-lg border px-4 py-3 transition-colors ${active ? "border-accent/60 bg-accent/5" : "border-line hover:bg-secondary/60"}`}
              >
                <div className="flex items-center gap-3">
                  <div className="min-w-0 flex-1">
                    <p className="flex flex-wrap items-center gap-2 text-sm font-medium">
                      {row.spec.name}
                      {row.spec.role === "Default" && <Badge>Recommended</Badge>}
                    </p>
                    <p className="mt-1 font-mono text-[11px] text-muted">
                      {bytes(row.spec.bytes)} · {row.spec.languages.join(", ") || "any"}
                    </p>
                  </div>
                  {row.status === "Ready" ? (
                    <Badge>
                      <Check size={11} /> Ready
                    </Badge>
                  ) : dl ? (
                    <span className="font-mono text-xs text-muted">{percent(dl.done, dl.total)}%</span>
                  ) : (
                    active && (
                      <Button
                        size="sm"
                        variant="primary"
                        onClick={(e) => {
                          e.stopPropagation();
                          onDownload(row);
                        }}
                      >
                        <Download size={13} /> {failed ? "Retry" : "Download"}
                      </Button>
                    )
                  )}
                </div>
                {dl && (
                  <div className="mt-3">
                    <Progress value={percent(dl.done, dl.total)} label={`${row.spec.name} download`} />
                  </div>
                )}
                {failed && <p className="mt-2 text-xs text-danger">{failed.error}</p>}
              </div>
            </li>
          );
        })}
      </ul>
    </div>
  );
}

function matches(chord: Key[], e: KeyboardEvent): boolean {
  const mods = chord.filter((k): k is "Ctrl" | "Shift" | "Alt" | "Super" => k === "Ctrl" || k === "Shift" || k === "Alt" || k === "Super");
  if (!mods.length) return false;
  const want = { Ctrl: e.ctrlKey, Shift: e.shiftKey, Alt: e.altKey, Super: e.metaKey };
  return mods.every((m) => want[m]);
}

function HotkeyStep({ chord }: { chord: Key[] | null }) {
  const [ok, setOk] = useState(false);
  useEvent(events.phaseEvent, (p) => {
    if (typeof p === "object" && p.Recording) setOk(true);
  });
  useEffect(() => {
    if (!chord) return;
    const onKey = (e: KeyboardEvent) => {
      if (matches(chord, e)) setOk(true);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [chord]);
  return (
    <div>
      <p className="eyebrow mb-3">Step 4 · Hotkey</p>
      <h1 className="font-display text-3xl font-medium tracking-tight">Hold your hotkey.</h1>
      <p className="mt-2 text-[15px] text-muted">Press and hold it now. It works in every app once setup is done.</p>
      <div className="mt-8 flex items-center justify-center gap-2">
        {chord && chord.length ? (
          chord.map((k, i) => (
            <span key={i} className="flex items-center gap-2">
              {i > 0 && <span className="text-muted">+</span>}
              <kbd
                className={`min-w-14 rounded-lg border px-4 py-3 text-center font-mono text-base shadow-[inset_0_-2px_0_rgba(0,0,0,0.08)] transition-colors ${ok ? "border-accent/60 bg-accent/10 text-accent" : "border-line bg-bg"}`}
              >
                {keyLabel(k)}
              </kbd>
            </span>
          ))
        ) : (
          <span className="text-sm text-muted">No hotkey set</span>
        )}
      </div>
      <p className={`mt-8 flex items-center justify-center gap-2 text-sm ${ok ? "text-accent" : "text-muted"}`}>
        {ok ? (
          <>
            <Check size={15} /> Heard your hotkey
          </>
        ) : (
          <>
            <Keyboard size={15} /> Waiting for {chordLabel(chord)}…
          </>
        )}
      </p>
      <p className="mt-3 text-center font-mono text-[11px] text-muted">Change it in Settings later</p>
    </div>
  );
}
