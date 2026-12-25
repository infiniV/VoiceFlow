import { useEffect, useState } from "react";
import { Link, useNavigate } from "react-router";
import { commands } from "@/lib/bindings";
import type { Settings_Serialize } from "@/lib/bindings";
import { bytes } from "@/lib/format";
import { Button, Logo } from "@/dashboard/components/ui";
import { Light } from "@/dashboard/components/Light";
import { useLoad } from "@/dashboard/hooks";
import { DownloadBar, useDownload } from "@/dashboard/routes/onboarding/Download";
import type { Download } from "@/dashboard/routes/onboarding/Download";
import { Speak } from "@/dashboard/routes/onboarding/Speak";
import { Try } from "@/dashboard/routes/onboarding/Try";
import { forgetStep, saveStep, savedStep } from "@/dashboard/routes/onboarding/step";
import type { Step } from "@/dashboard/routes/onboarding/step";
import { useSettings } from "@/dashboard/settings";
import { useV1 } from "@/dashboard/v1";

export function OnboardingPage() {
  const { settings } = useSettings();
  const paths = useLoad(() => commands.getPaths());
  if (!settings || (!paths.data && !paths.error)) return <div className="sky" />;
  return <Setup settings={settings} dir={paths.data?.data_dir ?? ""} />;
}

function Setup({ settings, dir }: { settings: Settings_Serialize; dir: string }) {
  const { save } = useSettings();
  const navigate = useNavigate();
  // "Set up again" opens this for a user who is set up already. It starts at the first step and can be left.
  const [again] = useState(settings.general.onboarding_done);
  const [step, setStep] = useState<Step>(() => (again ? 0 : savedStep(dir)));
  const [heard, setHeard] = useState(false);
  const [passed, setPassed] = useState(false);
  const download = useDownload(step > 0);

  const go = (to: Step) => {
    if (!again) saveStep(dir, to);
    setStep(to);
  };
  useEffect(() => {
    document.querySelector<HTMLElement>("[data-start]")?.focus();
  }, [step]);

  const finish = async () => {
    if (!settings.general.onboarding_done && !(await save({ general: { onboarding_done: true } }))) return false;
    forgetStep();
    return true;
  };

  return (
    <div className="ob">
      <div className="sky" />
      <header>
        <Logo />
        <div className="acts">
          {again && !passed && <Link to="/settings">Leave setup</Link>}
          {!passed && <span className="small soft num">{step + 1} of 3</span>}
        </div>
      </header>
      <main key={step}>
        {step === 0 && <Welcome download={download} onNext={() => go(1)} />}
        {step === 1 && (
          <Speak
            settings={settings}
            save={save}
            onNext={(yes) => {
              setHeard(yes);
              go(2);
            }}
            onBack={() => go(0)}
          />
        )}
        {step === 2 && (
          <Try
            settings={settings}
            save={save}
            heard={heard}
            modelReady={download.model?.status === "Ready"}
            onPassed={() => {
              setPassed(true);
              // Saved now, not on Done: closing the window here must not bring setup back.
              void finish();
            }}
            onDone={() => void finish().then((ok) => ok && navigate("/", { replace: true }))}
            onBack={() => go(1)}
          />
        )}
      </main>
      <Light scene="onboarding" className={`light fill ${["", "voice", ""][step]}`} />
      <DownloadBar download={download} goOnline={() => save({ general: { offline: false } })} />
    </div>
  );
}

/** Step 1: what it does, and the one download. */
function Welcome({ download: { model }, onNext }: { download: Download; onNext: () => void }) {
  const report = useLoad(() => commands.getCapabilities());
  return (
    <>
      <h1 className="hero">
        Hold a key. Talk.
        <br />
        Let go, and it's written.
      </h1>
      <p className="lead">In your terminal, your editor, any app. Your voice is turned into text on this computer and never leaves it.</p>
      {report.data?.caps.os === "MacOs" && <p className="small">VoiceFlow on macOS is experimental. It is tested less than on Linux and Windows, so some things may not work yet.</p>}
      <div className="acts">
        <Button variant="main" big data-start onClick={onNext}>
          Set it up
        </Button>
        {model && (
          <span className="small soft">
            {model.status === "Ready" ? "The speech model is already on this computer." : `Downloads ${bytes(model.spec.bytes)} once. After that it works offline.`}
          </span>
        )}
      </div>
      <OlderHistory />
    </>
  );
}

/** Offers what the older VoiceFlow wrote. Nothing is copied without the press. */
function OlderHistory() {
  const v1 = useV1();
  const [answer, setAnswer] = useState<{ ok: boolean; says: string } | null>(null);
  if (!v1.waiting && !answer) return null;
  return (
    <div className="acts small">
      {answer ? (
        <p role={answer.ok ? "status" : "alert"} className={answer.ok ? undefined : "alert"}>
          {answer.says}
        </p>
      ) : (
        <p>The older VoiceFlow left dictations on this computer.</p>
      )}
      {v1.waiting && (
        <Button disabled={v1.copying} onClick={() => void v1.copy().then(setAnswer)}>
          {v1.copying ? "Copying…" : "Copy them here"}
        </Button>
      )}
    </div>
  );
}
