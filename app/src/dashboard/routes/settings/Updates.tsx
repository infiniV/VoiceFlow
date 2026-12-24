import { useState } from "react";
import { commands, events } from "@/lib/bindings";
import type { UpdateState, UpdatesOff } from "@/lib/bindings";
import { bytes, dayLabel, percent, timeOfDay } from "@/lib/format";
import { errorMessage } from "@/lib/platform";
import { OfflineNote } from "@/dashboard/components/Offline";
import { Button, Option, Progress, Switch } from "@/dashboard/components/ui";
import { useEvent, useLoad } from "@/dashboard/hooks";

const OFF: Record<UpdatesOff, string> = {
  NotInstalled: "This copy was built from source, so it never looks for updates.",
  NoKey: "This copy has no key to check updates with, so it never looks for them. New versions are on the website.",
  PackageManager: "Your package manager updates VoiceFlow. The app itself never looks.",
};

/** What the updater is doing, in words. `on`: updates are on, so a ready one goes in on quit. */
function says(state: UpdateState, on: boolean): string {
  if (typeof state === "string") {
    return {
      Idle: "",
      Nothing: "There is no newer version for you to get.",
      Waiting: "VoiceFlow looks as soon as it has finished what it is doing for you.",
      Checking: "Looking…",
    }[state];
  }
  if ("Off" in state) return OFF[state.Off];
  if ("Downloading" in state) {
    const { version, done, total, paused } = state.Downloading;
    return paused ? `Version ${version} waits until you are done.` : `Downloading version ${version}, ${bytes(done)} of ${bytes(total)}.`;
  }
  if ("Ready" in state) return `Version ${state.Ready.version} is ready. ${on ? "It is installed when you quit VoiceFlow." : "Updates are off, so it is installed only if you say so."}`;
  if ("Available" in state) return `Version ${state.Available.version} is available.`;
  return state.Failed.why;
}

export function Updates({ on, offline, onChange, ...props }: { label: string; help?: string; hidden: boolean; on: boolean; offline: boolean; onChange: (v: boolean) => void }) {
  const { data, setData } = useLoad(() => commands.updates());
  useEvent(events.updateEvent, setData);
  const [error, setError] = useState<string | null>(null);
  const [installing, setInstalling] = useState(false);

  const check = async () => {
    setError(null);
    try {
      await commands.updateCheck();
    } catch (e) {
      setError(errorMessage(e));
    }
  };
  const install = async () => {
    setError(null);
    setInstalling(true);
    try {
      await commands.updateInstall();
    } catch (e) {
      setError(errorMessage(e));
      setInstalling(false);
    }
  };

  if (!data) return <Option data-row="updates" {...props} />;
  const { state, version, last_check } = data;
  const is = (name: string) => state === name || (typeof state === "object" && name in state);
  if (is("Off")) return <Option data-row="updates" {...props} help={`This is version ${version}. ${says(state, on)}`} />;

  const when = last_check === null ? null : new Date(last_check * 1000).toISOString();
  const looked = when ? `Last checked: ${dayLabel(when)}, ${timeOfDay(when)}.` : "Not checked yet.";
  const working = is("Waiting") || is("Checking") || is("Downloading");
  const now = says(state, on);
  return (
    <Option
      data-row="updates"
      {...props}
      below={
        <div className="grid gap-2">
          <p className="small">
            This is version {version}. {looked}
          </p>
          <p role="status" className={is("Failed") ? "small alert" : "small"}>
            {now}
          </p>
          {typeof state === "object" && "Downloading" in state && <Progress label="Downloading the update" value={percent(state.Downloading.done, state.Downloading.total)} />}
          {error && (
            <p role="alert" className="small alert">
              {error}
            </p>
          )}
          {offline && <OfflineNote id="updates-offline" here what="VoiceFlow doesn't look for updates" />}
          <div className="acts">
            {is("Ready") && (
              <Button disabled={installing} onClick={() => void install()}>
                {installing ? "Installing…" : "Install and restart"}
              </Button>
            )}
            {typeof state === "object" && "Available" in state && (
              <a href={state.Available.link} target="_blank" rel="noreferrer" className="small">
                Get version {state.Available.version}
              </a>
            )}
            <Button disabled={offline || working || installing} aria-describedby={offline ? "updates-offline" : undefined} onClick={() => void check()}>
              Check now
            </Button>
          </div>
        </div>
      }
    >
      <Switch label={props.label} checked={on} onChange={onChange} />
    </Option>
  );
}
