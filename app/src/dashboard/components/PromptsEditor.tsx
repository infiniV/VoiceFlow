import { useState } from "react";
import { Download, Plus, Trash2, Upload } from "lucide-react";
import { commands } from "@/lib/bindings";
import type { CleanupPrompt, Settings_Serialize } from "@/lib/bindings";
import { errorMessage, pickFile } from "@/lib/platform";
import { Button, IconButton, Input, Select, useToast } from "@/dashboard/components/ui";

/** `settings` with `prompts`, dropping selections (global and per app) that point at a removed prompt. */
export function withPrompts(settings: Settings_Serialize, prompts: CleanupPrompt[]): Settings_Serialize {
  const known = (id: string | null | undefined) => (id != null && prompts.some((p) => p.id === id) ? id : null);
  return {
    ...settings,
    text: { ...settings.text, cleanup: { ...settings.text.cleanup, prompts, prompt: known(settings.text.cleanup.prompt) } },
    output: { ...settings.output, per_app: settings.output.per_app.map((o) => ({ ...o, prompt: known(o.prompt) })) },
  };
}

export function newPromptId(prompts: CleanupPrompt[]): string {
  let n = prompts.length + 1;
  while (prompts.some((p) => p.id === `prompt-${n}`)) n++;
  return `prompt-${n}`;
}

const NEW_TEMPLATE = "Rewrite the text as a short, friendly message.\n\n${output}";

export function PromptSelect({ prompts, value, onChange, label, empty }: { prompts: CleanupPrompt[]; value: string | null | undefined; onChange: (id: string | null) => void; label: string; empty: string }) {
  return (
    <Select aria-label={label} value={value ?? ""} onChange={(e) => onChange(e.target.value || null)} className="max-w-64">
      <option value="">{empty}</option>
      {prompts.map((p) => (
        <option key={p.id} value={p.id}>
          {p.name}
        </option>
      ))}
    </Select>
  );
}

function Committed({ value, onCommit, label, multiline }: { value: string; onCommit: (v: string) => void; label: string; multiline?: boolean }) {
  const [draft, setDraft] = useState(value);
  const [prev, setPrev] = useState(value);
  if (prev !== value) {
    setPrev(value);
    setDraft(value);
  }
  const commit = () => draft.trim() !== "" && draft !== value && onCommit(draft);
  return multiline ? (
    <textarea
      aria-label={label}
      value={draft}
      rows={4}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      className="w-full rounded-md border border-line bg-surface px-3 py-2 font-mono text-xs outline-none focus:border-accent"
    />
  ) : (
    <Input aria-label={label} value={draft} onChange={(e) => setDraft(e.target.value)} onBlur={commit} onKeyDown={(e) => e.key === "Enter" && commit()} className="w-56" />
  );
}

async function pickSavePath(): Promise<string | null> {
  const { save } = await import("@tauri-apps/plugin-dialog");
  return save({ title: "Export prompts", defaultPath: "voiceflow-prompts.json", filters: [{ name: "Prompts", extensions: ["json"] }] });
}

export function PromptsEditor({ settings, onSave }: { settings: Settings_Serialize; onSave: (next: Settings_Serialize) => void }) {
  const toast = useToast();
  const prompts = settings.text.cleanup.prompts;
  const set = (next: CleanupPrompt[]) => onSave(withPrompts(settings, next));
  const update = (i: number, patch: Partial<CleanupPrompt>) => set(prompts.map((p, j) => (j === i ? { ...p, ...patch } : p)));
  const add = () => set([...prompts, { id: newPromptId(prompts), name: `Prompt ${prompts.length + 1}`, template: NEW_TEMPLATE }]);
  const importFile = async () => {
    try {
      const path = await pickFile("Import prompts", ["json"]);
      if (!path) return;
      const merged = await commands.promptsImport(path);
      set(merged);
      toast.push(`Imported ${merged.length - prompts.length} prompt${merged.length - prompts.length === 1 ? "" : "s"}`);
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };
  const exportFile = async () => {
    try {
      const path = await pickSavePath();
      if (!path) return;
      const n = await commands.promptsExport(path);
      toast.push(`Exported ${n} prompt${n === 1 ? "" : "s"}`);
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };
  return (
    <div className="w-full space-y-3">
      {prompts.map((p, i) => (
        <div key={p.id} data-prompt={p.id} className="space-y-2 rounded-md border border-line p-3">
          <div className="flex items-center gap-2">
            <Committed label="Prompt name" value={p.name} onCommit={(name) => update(i, { name })} />
            <span className="flex-1 truncate font-mono text-[11px] text-muted">{p.id}</span>
            <IconButton label={`Delete ${p.name}`} onClick={() => set(prompts.filter((_, j) => j !== i))}>
              <Trash2 size={15} />
            </IconButton>
          </div>
          <Committed label={`${p.name} template`} multiline value={p.template} onCommit={(template) => update(i, { template })} />
        </div>
      ))}
      <div className="flex flex-wrap gap-2">
        <Button size="sm" onClick={add}>
          <Plus size={14} /> Add prompt
        </Button>
        <Button size="sm" onClick={() => void importFile()}>
          <Upload size={14} /> Import
        </Button>
        <Button size="sm" onClick={() => void exportFile()} disabled={prompts.length === 0}>
          <Download size={14} /> Export
        </Button>
      </div>
    </div>
  );
}
