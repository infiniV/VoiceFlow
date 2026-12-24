import { useState } from "react";
import { commands } from "@/lib/bindings";
import { errorMessage } from "@/lib/platform";
import { Button, Field, Input, Option, useToast } from "@/dashboard/components/ui";

const WORD = "ERASE";

export function Erase(props: { label: string; help?: string; hidden: boolean }) {
  const toast = useToast();
  const [typed, setTyped] = useState<string | null>(null);
  const erase = () =>
    // The word the backend wants; the page asks for the one its button says.
    commands.resetAll("RESET").then(
      () => location.reload(),
      (e) => toast.push(`Not erased: ${errorMessage(e)}`, { tone: "error" }),
    );
  const confirm = typed !== null && (
    <div className="note bad">
      <p>This can't be undone.</p>
      <Field label={`Type ${WORD} to go on`} className="max-w-72">
        <Input autoFocus autoComplete="off" value={typed} onChange={(e) => setTyped(e.target.value)} />
      </Field>
      <div className="acts">
        <Button variant="danger" disabled={typed.trim() !== WORD} onClick={() => void erase()}>
          Erase everything
        </Button>
        <Button onClick={() => setTyped(null)}>Cancel</Button>
      </div>
    </div>
  );
  return (
    <Option data-row="erase" {...props} below={confirm}>
      {typed === null && (
        <Button variant="danger" onClick={() => setTyped("")}>
          Erase…
        </Button>
      )}
    </Option>
  );
}
