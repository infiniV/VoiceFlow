import { commands } from "@/lib/bindings";
import type { AppOverride_Serialize } from "@/lib/bindings";
import { Action, Field, Select } from "@/dashboard/components/ui";
import { useLoad } from "@/dashboard/hooks";
import { TextField } from "@/dashboard/routes/settings/TextField";

/** One line per app. The names offered are the apps the user has dictated into. */
export function Apps({ value, onChange }: { value: AppOverride_Serialize[]; onChange: (v: AppOverride_Serialize[]) => void }) {
  const seen = useLoad(async () => {
    const { items } = await commands.historyList({ search: null, offset: 0, limit: 200 });
    return [...new Set(items.flatMap((d) => d.app ?? []))].sort();
  });
  const update = (i: number, patch: Partial<AppOverride_Serialize>) => onChange(value.map((row, j) => (j === i ? { ...row, ...patch } : row)));
  return (
    <div className="grid gap-5">
      <datalist id="apps-seen">
        {seen.data?.map((app) => <option key={app} value={app} />)}
      </datalist>
      {value.map((row, i) => (
        <div key={i} role="group" aria-label={row.app || "New app"} className="grid items-end gap-3 sm:grid-cols-4">
          <Field label="App">
            <TextField label="App" value={row.app} list="apps-seen" placeholder="kitty" onCommit={(app) => update(i, { app: app.trim() })} />
          </Field>
          <Field label="Paste with">
            <Select value={row.chord ?? ""} onChange={(e) => update(i, { chord: (e.target.value || null) as AppOverride_Serialize["chord"] })} className="w-full">
              <option value="">Same as others</option>
              <option value="CtrlV">Ctrl V</option>
              <option value="CtrlShiftV">Ctrl Shift V</option>
              <option value="ShiftInsert">Shift Insert</option>
              <option value="CmdV">Cmd V</option>
            </Select>
          </Field>
          <Field label="Rewrite with AI">
            <Select value={row.cleanup == null ? "" : String(row.cleanup)} onChange={(e) => update(i, { cleanup: e.target.value === "" ? null : e.target.value === "true" })} className="w-full">
              <option value="">Same as others</option>
              <option value="true">Always</option>
              <option value="false">Never</option>
            </Select>
          </Field>
          <Field label="How it should read">
            <Select value={row.style ?? ""} onChange={(e) => update(i, { style: (e.target.value || null) as AppOverride_Serialize["style"] })} className="w-full">
              <option value="">Same as others</option>
              <option value="Natural">Tidy</option>
              <option value="Formal">Formal</option>
              <option value="Casual">Casual</option>
              <option value="Code">For code</option>
            </Select>
          </Field>
          <Action aria-label={`Remove ${row.app || "this app"}`} className="justify-self-start" onClick={() => onChange(value.filter((_, j) => j !== i))}>
            Remove
          </Action>
        </div>
      ))}
    </div>
  );
}
