import { useState } from "react";
import { commands } from "@/lib/bindings";
import { errorMessage, saveFile } from "@/lib/platform";
import { useCopy } from "@/dashboard/components/Snippet";
import { Action, Button, useToast } from "@/dashboard/components/ui";

/** The problem report. The user reads all of it before it can be saved, and what is saved is what they read. */
export function Report({ open: asked = false }: { open?: boolean }) {
  const toast = useToast();
  const copy = useCopy();
  const [text, setText] = useState<string | null>(null);
  const [wanted, setWanted] = useState(asked);

  const show = async () => {
    try {
      setText(await commands.reportText());
    } catch (e) {
      toast.push(`The report couldn't be made: ${errorMessage(e)}`, { tone: "error" });
    }
  };
  const save = async () => {
    try {
      const path = await saveFile("Save the report", "voiceflow-report.txt");
      if (!path) return;
      await commands.reportSave(path);
      toast.push(<span className="wrap-anywhere">Saved to {path}. Nothing was sent.</span>);
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };

  if (text === null)
    return (
      <div className="grid gap-3">
        {wanted && <p role="status">VoiceFlow stopped by accident the last time. A report says where, for whoever looks into it.</p>}
        <div className="acts">
          <Button onClick={() => void show()}>Save a report…</Button>
          <span className="small soft">You see all of it first. Nothing you said is in it, and nothing is sent.</span>
        </div>
      </div>
    );
  return (
    <section aria-label="Problem report" className="note">
      <p>This is the whole report. Read it, then save it where you like. VoiceFlow sends it to nobody.</p>
      <pre tabIndex={0} aria-label="The report" className="in small max-h-96 overflow-auto font-code whitespace-pre">
        {text}
      </pre>
      <div className="acts">
        <Button variant="main" onClick={() => void save()}>
          Save
        </Button>
        <Button onClick={() => void copy(text)}>Copy</Button>
        <Action
          onClick={() => {
            setText(null);
            setWanted(false);
          }}
        >
          Close
        </Action>
      </div>
    </section>
  );
}
