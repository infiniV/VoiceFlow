import { useState } from "react";
import { commands } from "@/lib/bindings";
import type { Fix as How } from "@/lib/bindings";
import { Snippet } from "@/dashboard/components/Snippet";
import { Button } from "@/dashboard/components/ui";
import { errorMessage } from "@/lib/platform";

/** What to do about something this desktop lacks: lines or a command to copy, a page to read, or a page of the system's settings. */
export function Fix({ fix }: { fix: How }) {
  const text = fix.Snippet?.text ?? fix.Command?.cmd;
  if (text) {
    const label = (fix.Snippet ?? fix.Command)!.label;
    return (
      <>
        <p className="small mb-2">
          {label}
          {fix.Command?.needs_root && " It asks for your administrator password."}
        </p>
        <Snippet text={text} label={label} />
      </>
    );
  }
  if (fix.Link) {
    return (
      <a href={fix.Link.url} target="_blank" rel="noreferrer" className="small">
        {fix.Link.label}
      </a>
    );
  }
  if (fix.OpenSettings) return <OpenSettings {...fix.OpenSettings} />;
  return null;
}

/** The words say where to look as well: macOS moves these pages, and then the button opens System Settings at its start. */
function OpenSettings({ label, pane }: { label: string; pane: string }) {
  const [failed, setFailed] = useState("");
  const open = () => commands.openSystemSettings(pane).then(() => setFailed(""), (e) => setFailed(errorMessage(e)));
  return (
    <div className="grid justify-items-start gap-2">
      <p className="small">{label}</p>
      <Button onClick={() => void open()}>Open System Settings</Button>
      {failed && (
        <p role="alert" className="small alert">
          {failed}
        </p>
      )}
    </div>
  );
}
