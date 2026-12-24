import { useState } from "react";
import { commands } from "@/lib/bindings";
import type { Fix as How } from "@/lib/bindings";
import { Snippet } from "@/dashboard/components/Snippet";
import { Button } from "@/dashboard/components/ui";
import { errorMessage } from "@/lib/platform";

/** What to do about something this desktop lacks: lines or a command to copy, a page to read, a question to answer, or where to look. */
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
  if (fix.Allow) return <Allow label={fix.Allow.label} />;
  // The app cannot open the system's own settings, so it says where to look.
  return <p className="small">{fix.OpenSettings?.label}</p>;
}

/** The desktop asks in a window of its own. When it agrees, the report changes and this goes away. */
function Allow({ label }: { label: string }) {
  const [says, setSays] = useState("");
  const [asking, setAsking] = useState(false);

  const ask = async () => {
    setAsking(true);
    setSays("Your desktop is asking you now. Say yes in its window.");
    try {
      setSays((await commands.allowPaste()) ? "Allowed. VoiceFlow can paste now." : "Your desktop didn't allow it. You can ask again.");
    } catch (e) {
      setSays(errorMessage(e));
    }
    setAsking(false);
  };

  return (
    <div className="grid justify-items-start gap-2">
      <Button disabled={asking} onClick={() => void ask()}>
        {label}
      </Button>
      <p role="status" className="small">
        {says}
      </p>
    </div>
  );
}
