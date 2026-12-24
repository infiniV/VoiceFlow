import { useEffect, useRef, useState } from "react";
import { commands } from "@/lib/bindings";
import type { DeviceKey, Settings_Deserialize, Settings_Serialize } from "@/lib/bindings";
import { Action, Button } from "@/dashboard/components/ui";
import { useLoad } from "@/dashboard/hooks";
import { reducedMotion } from "@/lib/aurora";
import { Microphone, micInUse } from "@/dashboard/routes/settings/Microphone";
import { useMic } from "@/dashboard/routes/settings/MicTest";

const SILENT_MS = 5_000;

/** Step 2: the light moves with the voice, so the user sees that the right microphone hears them. */
export function Speak({ settings, save, onNext, onBack }: { settings: Settings_Serialize; save: (p: Settings_Deserialize) => Promise<unknown>; onNext: (heard: boolean) => void; onBack: () => void }) {
  const { hears, error, again } = useMic();
  const devices = useLoad(() => commands.listDevices());
  const [silent, setSilent] = useState(false);
  const [round, setRound] = useState(0);
  const main = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    const timer = setTimeout(() => setSilent(true), SILENT_MS);
    return () => clearTimeout(timer);
  }, [round]);

  const restart = () => {
    setSilent(false);
    setRound((r) => r + 1);
    again();
  };
  const pick = async (input: DeviceKey | null) => {
    await save({ audio: { input } });
    restart();
  };
  // "Skip for now" goes away when it hears the user. If it had the keyboard, the button that replaces it gets it.
  useEffect(() => {
    if (hears && document.activeElement === document.body) main.current?.focus();
  }, [hears]);

  const none = devices.data?.length === 0;
  const mic = devices.data && micInUse(settings, devices.data);
  const name = mic?.name ?? "the microphone you picked";
  const others = (devices.data?.length ?? 0) > 1;

  return (
    <>
      <h1 className="hero" tabIndex={-1} data-start>
        Say something.
      </h1>
      <p className="lead" role="status">
        {none
          ? "No microphone found. Connect one, then look again."
          : error && !hears
            ? `${name[0].toUpperCase()}${name.slice(1)} couldn't be opened. ${others ? "Try another one, or connect it again." : "Connect it again, then look again."}`
            : silent && !hears
              ? `Nothing yet from ${name}. ${others ? "Try another one, or check" : "Check"} that it isn't muted.`
              : reducedMotion()
                ? "The button lights up when VoiceFlow hears you."
                : "What you see below is your voice. Louder is wider."}
      </p>
      <div className="acts">
        {none || (error && !hears) ? (
          <Button
            variant="main"
            big
            onClick={() => {
              void devices.reload();
              restart();
            }}
          >
            Look again
          </Button>
        ) : (
          <Button ref={main} variant="main" big disabled={!hears} onClick={() => onNext(true)}>
            That's me
          </Button>
        )}
        {!none && <Microphone settings={settings} devices={devices.data} onPick={(key) => void pick(key)} />}
        {!hears && (
          <Action onClick={() => onNext(false)}>
            Skip for now
          </Action>
        )}
        <Action onClick={onBack}>Back</Action>
      </div>
    </>
  );
}
