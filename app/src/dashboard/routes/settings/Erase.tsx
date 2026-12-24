import { useState } from "react";
import { commands } from "@/lib/bindings";
import { bytes } from "@/lib/format";
import { errorMessage } from "@/lib/platform";
import { Button, Field, Input, Option, Switch } from "@/dashboard/components/ui";
import { useLoad } from "@/dashboard/hooks";
import { forgetStep } from "@/dashboard/routes/onboarding/step";

const WORD = "ERASE";

type Stage = "closed" | "asking" | "erasing" | { left: string[] };

export function Erase(props: { label: string; help?: string; hidden: boolean }) {
  const [stage, setStage] = useState<Stage>("closed");
  const [typed, setTyped] = useState("");
  const [models, setModels] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const rows = useLoad(() => commands.listModels());
  const size = (rows.data ?? []).reduce((sum, m) => (m.status === "Ready" ? sum + m.spec.bytes : sum), 0);

  const close = () => {
    setStage("closed");
    setTyped("");
    setModels(false);
    setError(null);
  };
  const erase = async () => {
    setStage("erasing");
    setError(null);
    try {
      // The word the backend wants; the page asks for the one its button says.
      const { left } = await commands.resetAll("RESET", models);
      forgetStep();
      if (left.length === 0) return location.reload();
      setStage({ left });
    } catch (e) {
      setError(`Nothing was erased. ${errorMessage(e)}`);
      setStage("asking");
    }
  };

  const busy = stage === "erasing";
  const below =
    typeof stage === "object" ? (
      <div role="alert" className="note bad">
        <p>Most of it is erased. This is still there:</p>
        <ul className="small wrap-anywhere">
          {stage.left.map((says) => (
            <li key={says}>{says}</li>
          ))}
        </ul>
        <div className="acts">
          <Button onClick={() => location.reload()}>Start over</Button>
        </div>
      </div>
    ) : (
      stage !== "closed" && (
        <div className="note bad">
          <p>This can't be undone. It deletes your dictations, words, meetings, recordings, settings, saved keys and logs from this computer.</p>
          <label className="inline-flex items-center gap-3">
            <Switch label="Delete the speech models too" checked={models} onChange={setModels} />
            <span aria-hidden="true">Delete the speech models too{size > 0 && `, ${bytes(size)}`}</span>
          </label>
          <p className="small soft">Nothing personal is in them. Without them, setup downloads one again.</p>
          <Field label={`Type ${WORD} to go on`} className="max-w-72">
            <Input autoFocus autoComplete="off" value={typed} disabled={busy} onChange={(e) => setTyped(e.target.value)} />
          </Field>
          {error && (
            <p role="alert" className="alert">
              {error}
            </p>
          )}
          <div className="acts">
            <Button variant="danger" disabled={busy || typed.trim() !== WORD} onClick={() => void erase()}>
              {busy ? "Erasing…" : "Erase everything"}
            </Button>
            <Button disabled={busy} onClick={close}>
              Cancel
            </Button>
          </div>
        </div>
      )
    );
  return (
    <Option data-row="erase" {...props} below={below}>
      {stage === "closed" && (
        <Button variant="danger" onClick={() => setStage("asking")}>
          Erase…
        </Button>
      )}
    </Option>
  );
}
