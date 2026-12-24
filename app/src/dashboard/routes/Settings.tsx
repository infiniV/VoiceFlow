import { useEffect, useState } from "react";
import { useLocation } from "react-router";
import { Plus, Trash2 } from "lucide-react";
import { commands } from "@/lib/bindings";
import type { AppOverride_Serialize, Chord, CleanupPrompt, DeviceInfo, Key, Language, ModelRow_Serialize, ProviderKind, ProviderRow_Serialize, Retention, Settings_Serialize } from "@/lib/bindings";
import { chordLabel, plural } from "@/lib/format";
import { getPath, setPath } from "@/lib/merge";
import { errorMessage } from "@/lib/platform";
import { Badge, Button, IconButton, Input, PageHeader, Panel, Select, Switch, useToast } from "@/dashboard/components/ui";
import { useLoad } from "@/dashboard/hooks";
import { useSettings } from "@/dashboard/settings";
import { PromptSelect, PromptsEditor } from "@/dashboard/components/PromptsEditor";
import { fields, languages, sections } from "@/dashboard/routes/settingsFields";
import type { Field } from "@/dashboard/routes/settingsFields";

type Lookups = { devices: DeviceInfo[]; models: ModelRow_Serialize[]; providers: ProviderRow_Serialize[] };

const MODS: Record<string, Key> = { Control: "Ctrl", Shift: "Shift", Alt: "Alt", Meta: "Super", OS: "Super", Super: "Super" };
const ORDER: string[] = ["Ctrl", "Shift", "Alt", "Super", "Fn"];
const NAMED: Record<string, Key> = {
  " ": { Named: "Space" },
  Insert: { Named: "Insert" },
  Pause: { Named: "Pause" },
  ScrollLock: { Named: "ScrollLock" },
  CapsLock: { Named: "CapsLock" },
  Escape: { Named: "Escape" },
  Enter: { Named: "Enter" },
  Tab: { Named: "Tab" },
};

export function keyFromEvent(e: { key: string; code: string }): Key | null {
  if (e.code === "ControlRight") return { Named: "RightCtrl" };
  if (e.code === "AltRight") return { Named: "RightAlt" };
  if (MODS[e.key]) return MODS[e.key];
  if (NAMED[e.key]) return NAMED[e.key];
  const f = /^F(\d{1,2})$/.exec(e.key);
  if (f) return { F: Number(f[1]) };
  if (e.key.length === 1) return { Char: e.key.toLowerCase() };
  return null;
}

export function normalizeChord(keys: Key[]): Chord {
  const mods = ORDER.filter((m) => keys.includes(m as Key)) as Key[];
  const rest = keys.filter((k) => typeof k !== "string");
  return [...mods, ...rest.slice(-1)];
}

function ChordInput({ value, onChange, label }: { value: Chord | null; onChange: (c: Chord | null) => void; label: string }) {
  const [capturing, setCapturing] = useState(false);
  const [held, setHeld] = useState<Key[]>([]);
  useEffect(() => {
    if (!capturing) return;
    let acc: Key[] = [];
    const down = (e: KeyboardEvent) => {
      e.preventDefault();
      if (e.key === "Escape" && acc.length === 0) {
        setCapturing(false);
        return;
      }
      const k = keyFromEvent(e);
      if (k && !acc.some((x) => JSON.stringify(x) === JSON.stringify(k))) acc = [...acc, k];
      setHeld(acc);
    };
    const up = (e: KeyboardEvent) => {
      e.preventDefault();
      if (acc.length) onChange(normalizeChord(acc));
      setCapturing(false);
      setHeld([]);
    };
    window.addEventListener("keydown", down, true);
    window.addEventListener("keyup", up, true);
    return () => {
      window.removeEventListener("keydown", down, true);
      window.removeEventListener("keyup", up, true);
    };
  }, [capturing, onChange]);
  return (
    <div className="flex items-center gap-2">
      <button
        type="button"
        aria-label={label}
        onClick={() => setCapturing(true)}
        className={`h-9 min-w-36 rounded-md border px-3 font-mono text-sm transition-colors ${capturing ? "border-accent text-accent-ink" : "border-line bg-surface hover:border-fg/20"}`}
      >
        {capturing ? (held.length ? chordLabel(normalizeChord(held)) : "Press keys…") : chordLabel(value)}
      </button>
      {value && !capturing && (
        <Button size="sm" variant="ghost" onClick={() => onChange(null)}>
          Clear
        </Button>
      )}
    </div>
  );
}

function TextField({ value, onCommit, placeholder, multiline, label }: { value: string; onCommit: (v: string) => void; placeholder?: string; multiline?: boolean; label: string }) {
  const [draft, setDraft] = useState(value);
  const [prev, setPrev] = useState(value);
  if (prev !== value) {
    setPrev(value);
    setDraft(value);
  }
  const commit = () => draft !== value && onCommit(draft);
  return multiline ? (
    <textarea
      aria-label={label}
      value={draft}
      placeholder={placeholder}
      rows={3}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      className="w-80 rounded-md border border-line bg-surface px-3 py-2 text-sm outline-none focus:border-accent"
    />
  ) : (
    <Input aria-label={label} value={draft} placeholder={placeholder} onChange={(e) => setDraft(e.target.value)} onBlur={commit} onKeyDown={(e) => e.key === "Enter" && commit()} className="w-64" />
  );
}

function PerAppEditor({ value, onChange, prompts }: { value: AppOverride_Serialize[]; onChange: (v: AppOverride_Serialize[]) => void; prompts: CleanupPrompt[] }) {
  const update = (i: number, patch: Partial<AppOverride_Serialize>) => onChange(value.map((row, j) => (j === i ? { ...row, ...patch } : row)));
  return (
    <div className="w-full space-y-2">
      {value.map((row, i) => (
        <div key={i} className="flex flex-wrap items-center gap-2">
          <TextField label="App id" value={row.app} placeholder="app id, e.g. kitty" onCommit={(app) => update(i, { app })} />
          <Select aria-label="Paste shortcut" value={row.chord ?? ""} onChange={(e) => update(i, { chord: (e.target.value || null) as AppOverride_Serialize["chord"] })}>
            <option value="">Default paste</option>
            <option value="CtrlV">Ctrl+V</option>
            <option value="CtrlShiftV">Ctrl+Shift+V</option>
            <option value="ShiftInsert">Shift+Insert</option>
            <option value="CmdV">Cmd+V</option>
          </Select>
          <Select aria-label="Cleanup" value={row.cleanup == null ? "" : String(row.cleanup)} onChange={(e) => update(i, { cleanup: e.target.value === "" ? null : e.target.value === "true" })}>
            <option value="">Default cleanup</option>
            <option value="true">Cleanup on</option>
            <option value="false">Cleanup off</option>
          </Select>
          <Select aria-label="Style" value={row.style ?? ""} onChange={(e) => update(i, { style: (e.target.value || null) as AppOverride_Serialize["style"] })}>
            <option value="">Default style</option>
            {["Natural", "Formal", "Casual", "Code"].map((s) => (
              <option key={s} value={s}>
                {s}
              </option>
            ))}
          </Select>
          <PromptSelect label="Prompt" empty="Default prompt" prompts={prompts} value={row.prompt} onChange={(prompt) => update(i, { prompt })} />
          <IconButton label="Remove override" onClick={() => onChange(value.filter((_, j) => j !== i))}>
            <Trash2 size={15} />
          </IconButton>
        </div>
      ))}
      <Button size="sm" onClick={() => onChange([...value, { app: "", chord: null, cleanup: null, style: null, prompt: null }])}>
        <Plus size={14} /> Add app
      </Button>
    </div>
  );
}

function Control({ field, settings, lookups, onChange, onSave }: { field: Field; settings: Settings_Serialize; lookups: Lookups; onChange: (v: unknown) => void; onSave: (next: Settings_Serialize) => void }) {
  const value = getPath(settings, field.path);
  const k = field.kind;
  switch (k.type) {
    case "bool":
      return <Switch label={field.label} checked={Boolean(value)} onChange={onChange} />;
    case "enum":
      return (
        <Select aria-label={field.label} value={String(value)} onChange={(e) => onChange(e.target.value)}>
          {k.options.map((o) => (
            <option key={o.value} value={o.value}>
              {o.label}
            </option>
          ))}
        </Select>
      );
    case "text":
      return (
        <TextField
          label={field.label}
          value={(value as string | null) ?? ""}
          placeholder={k.placeholder}
          multiline={k.multiline}
          onCommit={(v) => onChange(k.nullable && v.trim() === "" ? null : v)}
        />
      );
    case "chord":
      return <ChordInput label={field.label} value={value as Chord | null} onChange={onChange} />;
    case "method": {
      const v = value as Settings_Serialize["hotkeys"]["method"];
      return (
        <Select aria-label={field.label} value={v === "Auto" ? "Auto" : v.Force} onChange={(e) => onChange(e.target.value === "Auto" ? "Auto" : { Force: e.target.value })}>
          <option value="Auto">Auto</option>
          {k.options.map((m) => (
            <option key={m} value={m}>
              {m}
            </option>
          ))}
        </Select>
      );
    }
    case "device": {
      const list = lookups.devices.filter((d) => d.kind === k.kind);
      return (
        <Select aria-label={field.label} value={(value as string | null) ?? ""} onChange={(e) => onChange(e.target.value || null)} className="max-w-72">
          <option value="">{k.kind === "Mic" ? "System default" : "Default monitor"}</option>
          {list.map((d) => (
            <option key={d.key} value={d.key}>
              {d.name}
            </option>
          ))}
        </Select>
      );
    }
    case "model": {
      const ready = lookups.models.filter((m) => m.status === "Ready" && m.spec.family !== "Vad" && m.spec.family !== "Diarization");
      const known = ready.some((m) => m.spec.id === value);
      return (
        <Select aria-label={field.label} value={String(value)} onChange={(e) => onChange(e.target.value)} className="max-w-72">
          {!known && <option value={String(value)}>{String(value)}</option>}
          {ready.map((m) => (
            <option key={m.spec.id} value={m.spec.id}>
              {m.spec.name}
            </option>
          ))}
        </Select>
      );
    }
    case "language": {
      const v = value as Language;
      return (
        <Select aria-label={field.label} value={v === "Auto" ? "Auto" : v.Code} onChange={(e) => onChange(e.target.value === "Auto" ? "Auto" : { Code: e.target.value })}>
          <option value="Auto">Detect automatically</option>
          {languages.map((c) => (
            <option key={c} value={c}>
              {new Intl.DisplayNames(["en"], { type: "language" }).of(c) ?? c}
            </option>
          ))}
        </Select>
      );
    }
    case "provider":
      return (
        <Select aria-label={field.label} value={(value as string | null) ?? ""} onChange={(e) => onChange(e.target.value || null)}>
          <option value="">None</option>
          {lookups.providers.map((p) => (
            <option key={p.provider.id} value={p.provider.id}>
              {p.provider.name}
            </option>
          ))}
        </Select>
      );
    case "perApp":
      return <PerAppEditor value={value as AppOverride_Serialize[]} onChange={onChange} prompts={settings.text.cleanup.prompts} />;
    case "prompts":
      return <PromptsEditor settings={settings} onSave={onSave} />;
    case "promptSelect":
      return <PromptSelect label={field.label} empty="Built-in" prompts={settings.text.cleanup.prompts} value={value as string | null} onChange={onChange} />;
  }
}

function Providers({ providers, reload }: { providers: ProviderRow_Serialize[]; reload: () => void }) {
  const toast = useToast();
  const [draft, setDraft] = useState({ name: "", kind: "OpenAiCompatible" as ProviderKind, base_url: "", key: "", model: "" });
  const run = async (p: Promise<unknown>, ok?: string) => {
    try {
      await p;
      if (ok) toast.push(ok);
      reload();
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };
  const add = () => {
    const id = draft.name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
    if (!id || !draft.base_url) return;
    void run(commands.providerUpsert({ id, kind: draft.kind, name: draft.name, base_url: draft.base_url, default_model: draft.model || null }, draft.key || null), `Added ${draft.name}`);
    setDraft({ name: "", kind: "OpenAiCompatible", base_url: "", key: "", model: "" });
  };
  return (
    <Panel className="p-6" >
      <div id="providers" className="mb-5 scroll-mt-8">
        <h2 className="font-display text-xl font-medium">LLM providers</h2>
        <p className="mt-1 text-sm text-muted">Used by AI cleanup and meeting summaries. Keys go to the system keyring, never the settings file.</p>
      </div>
      <ul className="divide-y divide-line">
        {providers.map((p) => (
          <li key={p.provider.id} className="flex flex-wrap items-center gap-3 py-3">
            <div className="min-w-0 flex-1">
              <p className="text-sm font-medium">
                {p.provider.name} {p.preset && <span className="font-mono text-[11px] text-muted">preset</span>}
              </p>
              <p className="truncate font-mono text-xs text-muted">{p.provider.base_url}</p>
            </div>
            {p.has_key ? <Badge>key saved</Badge> : <Badge tone="muted">no key</Badge>}
            <KeyInput onSave={(key) => run(commands.providerUpsert(p.provider, key), `Saved key for ${p.provider.name}`)} />
            <Button size="sm" onClick={() => run(commands.providerTest(p.provider.id).then((ms) => toast.push(`${p.provider.name} answered in ${ms} ms`)))}>
              Test
            </Button>
            {!p.preset && (
              <IconButton label={`Delete ${p.provider.name}`} onClick={() => run(commands.providerDelete(p.provider.id))}>
                <Trash2 size={15} />
              </IconButton>
            )}
          </li>
        ))}
      </ul>
      <div className="mt-4 flex flex-wrap items-center gap-2 border-t border-line pt-4">
        <Input aria-label="Provider name" placeholder="Name" value={draft.name} onChange={(e) => setDraft({ ...draft, name: e.target.value })} className="w-36" />
        <Select aria-label="Provider kind" value={draft.kind} onChange={(e) => setDraft({ ...draft, kind: e.target.value as ProviderKind })}>
          <option value="OpenAiCompatible">OpenAI-compatible</option>
          <option value="Anthropic">Anthropic</option>
        </Select>
        <Input aria-label="Base URL" placeholder="https://…/v1" value={draft.base_url} onChange={(e) => setDraft({ ...draft, base_url: e.target.value })} className="w-56" />
        <Input aria-label="Default model" placeholder="Model" value={draft.model} onChange={(e) => setDraft({ ...draft, model: e.target.value })} className="w-32" />
        <Input aria-label="API key" type="password" placeholder="API key" value={draft.key} onChange={(e) => setDraft({ ...draft, key: e.target.value })} className="w-36" />
        <Button onClick={add} disabled={!draft.name || !draft.base_url}>
          <Plus size={14} /> Add
        </Button>
      </div>
    </Panel>
  );
}

function KeyInput({ onSave }: { onSave: (key: string) => void }) {
  const [key, setKey] = useState("");
  return (
    <form
      className="flex items-center gap-1"
      onSubmit={(e) => {
        e.preventDefault();
        if (key) onSave(key);
        setKey("");
      }}
    >
      <Input aria-label="New API key" type="password" placeholder="Set key" value={key} onChange={(e) => setKey(e.target.value)} className="h-7 w-28 text-xs" />
    </form>
  );
}

const RETENTION_DAYS: Record<Retention, number> = { Days7: 7, Days30: 30, Days90: 90, Forever: Infinity };

function RetentionConfirm({ count, onConfirm, onCancel }: { count: number; onConfirm: () => void; onCancel: () => void }) {
  return (
    <div role="alert" className="flex flex-wrap items-center gap-2 rounded-md border border-danger/40 px-3 py-2 text-sm">
      <span>
        This will delete {plural(count, "entry", "entries")} now. Starred entries are kept.
      </span>
      <Button size="sm" variant="danger" onClick={onConfirm}>
        Delete {count}
      </Button>
      <Button size="sm" variant="ghost" onClick={onCancel}>
        Cancel
      </Button>
    </div>
  );
}

function DangerZone() {
  const toast = useToast();
  const [confirm, setConfirm] = useState("");
  return (
    <Panel className="border-danger/30 p-6">
      <h2 className="font-display text-xl font-medium text-danger">Reset everything</h2>
      <p className="mt-1 text-sm text-muted">Deletes history, dictionary, recordings and settings. Models stay. Type RESET to confirm.</p>
      <div className="mt-4 flex items-center gap-2">
        <Input aria-label="Type RESET" value={confirm} onChange={(e) => setConfirm(e.target.value)} placeholder="RESET" className="w-32 font-mono" />
        <Button
          variant="danger"
          disabled={confirm !== "RESET"}
          onClick={() =>
            commands.resetAll(confirm).then(
              () => location.reload(),
              (e) => toast.push(errorMessage(e), { tone: "error" }),
            )
          }
        >
          Reset
        </Button>
      </div>
    </Panel>
  );
}

export function SettingsPage() {
  const { settings, save } = useSettings();
  const location = useLocation();
  const devices = useLoad(async () => [...(await commands.listDevices()), ...(await commands.meetingSources().catch(() => [] as DeviceInfo[]))]);
  const models = useLoad(() => commands.listModels());
  const providers = useLoad(() => commands.providersList());
  const toast = useToast();
  const [pendingRetention, setPendingRetention] = useState<{ value: Retention; count: number } | null>(null);
  const lookups: Lookups = {
    devices: (devices.data ?? []).filter((d, i, all) => all.findIndex((x) => x.key === d.key) === i),
    models: models.data ?? [],
    providers: providers.data ?? [],
  };

  useEffect(() => {
    if (!settings || !location.hash) return;
    document.getElementById(location.hash.slice(1))?.scrollIntoView({ block: "start" });
  }, [settings, location.hash]);

  if (!settings) return <p className="text-sm text-muted">Loading settings…</p>;

  const commit = (path: string, v: unknown) => void save(setPath(settings, path, v));
  const change = (path: string, v: unknown) => {
    setPendingRetention(null);
    if (path !== "history.retention" || RETENTION_DAYS[v as Retention] >= RETENTION_DAYS[settings.history.retention]) return commit(path, v);
    commands.historyRetentionPreview(v as Retention).then(
      (count) => (count > 0 ? setPendingRetention({ value: v as Retention, count }) : commit(path, v)),
      (e) => toast.push(`Could not count entries: ${errorMessage(e)}`, { tone: "error" }),
    );
  };

  return (
    <>
      <PageHeader title="Settings" lead="Changes save as you make them." />
      <nav aria-label="Sections" className="mb-8 flex flex-wrap gap-1.5">
        {[...sections, { id: "providers", title: "Providers" }].map((s) => (
          <a key={s.id} href={`#/settings#${s.id}`} onClick={(e) => (e.preventDefault(), document.getElementById(s.id)?.scrollIntoView({ behavior: "smooth" }))} className="rounded-md px-2.5 py-1 text-[13px] text-muted hover:bg-secondary hover:text-fg focus-visible:outline-2 focus-visible:outline-accent-ink">
            {s.title}
          </a>
        ))}
      </nav>
      <div className="space-y-6">
        {sections.map((s) => (
          <Panel key={s.id} className="p-6">
            <div id={s.id} className="mb-2 scroll-mt-8">
              <h2 className="font-display text-xl font-medium">{s.title}</h2>
              <p className="mt-1 text-sm text-muted">{s.lead}</p>
            </div>
            <div className="divide-y divide-line">
              {fields
                .filter((f) => f.section === s.id)
                .map((f) => (
                  <div key={f.path} data-field={f.path} className={`flex gap-6 py-4 ${f.kind.type === "perApp" || f.kind.type === "prompts" ? "flex-col" : "items-center justify-between"}`}>
                    <div className="min-w-0">
                      <p className="text-sm font-medium">{f.label}</p>
                      {f.help && <p className="mt-0.5 text-[13px] text-muted">{f.help}</p>}
                    </div>
                    <div className="flex flex-col items-end gap-2">
                      <Control field={f} settings={settings} lookups={lookups} onChange={(v) => change(f.path, v)} onSave={(next) => void save(next)} />
                      {f.path === "history.retention" && pendingRetention && (
                        <RetentionConfirm
                          count={pendingRetention.count}
                          onConfirm={() => {
                            commit(f.path, pendingRetention.value);
                            setPendingRetention(null);
                          }}
                          onCancel={() => setPendingRetention(null)}
                        />
                      )}
                    </div>
                  </div>
                ))}
            </div>
          </Panel>
        ))}
        <Providers providers={lookups.providers} reload={() => void providers.reload()} />
        <DangerZone />
      </div>
    </>
  );
}
