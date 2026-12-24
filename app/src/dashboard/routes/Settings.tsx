import { useEffect, useState } from "react";
import { Link, useLocation } from "react-router";
import { commands } from "@/lib/bindings";
import type { AppOverride_Serialize, Chord, DeviceInfo, Language, ModelRow_Serialize, ProviderKind, ProviderRow_Serialize, Retention, Settings_Serialize } from "@/lib/bindings";
import { plural } from "@/lib/format";
import { ChordInput } from "@/dashboard/components/ChordInput";
import { getPath, setPath } from "@/lib/merge";
import { errorMessage } from "@/lib/platform";
import { Action, Button, Input, Option, Select, Switch, TextArea, useToast } from "@/dashboard/components/ui";
import { useLoad } from "@/dashboard/hooks";
import { useSettings } from "@/dashboard/settings";
import { fields, languages, sections } from "@/dashboard/routes/settingsFields";
import type { Field } from "@/dashboard/routes/settingsFields";

type Lookups = { devices: DeviceInfo[]; models: ModelRow_Serialize[]; providers: ProviderRow_Serialize[] };

function TextField({ value, onCommit, placeholder, multiline, label }: { value: string; onCommit: (v: string) => void; placeholder?: string; multiline?: boolean; label: string }) {
  const [draft, setDraft] = useState(value);
  const [prev, setPrev] = useState(value);
  if (prev !== value) {
    setPrev(value);
    setDraft(value);
  }
  const commit = () => draft !== value && onCommit(draft);
  return multiline ? (
    <TextArea
      aria-label={label}
      value={draft}
      placeholder={placeholder}
      rows={3}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
    />
  ) : (
    <Input aria-label={label} value={draft} placeholder={placeholder} onChange={(e) => setDraft(e.target.value)} onBlur={commit} onKeyDown={(e) => e.key === "Enter" && commit()} className="max-w-64" />
  );
}

function PerAppEditor({ value, onChange }: { value: AppOverride_Serialize[]; onChange: (v: AppOverride_Serialize[]) => void }) {
  const update = (i: number, patch: Partial<AppOverride_Serialize>) => onChange(value.map((row, j) => (j === i ? { ...row, ...patch } : row)));
  return (
    <div className="grid justify-items-start gap-4">
      {value.map((row, i) => (
        <div key={i} className="acts">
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
          <Action aria-label={`Remove ${row.app || "this app"}`} onClick={() => onChange(value.filter((_, j) => j !== i))}>
            Remove
          </Action>
        </div>
      ))}
      <Button onClick={() => onChange([...value, { app: "", chord: null, cleanup: null, style: null }])}>Add an app</Button>
    </div>
  );
}

function Control({ field, settings, lookups, onChange }: { field: Field; settings: Settings_Serialize; lookups: Lookups; onChange: (v: unknown) => void }) {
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
        <Select aria-label={field.label} value={(value as string | null) ?? ""} onChange={(e) => onChange(e.target.value || null)}>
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
        <Select aria-label={field.label} value={String(value)} onChange={(e) => onChange(e.target.value)}>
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
      return <PerAppEditor value={value as AppOverride_Serialize[]} onChange={onChange} />;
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
    <section id="providers" className="mt-10 scroll-mt-6">
      <h2>AI services</h2>
      <p className="small soft mb-2">For AI cleanup and meeting summaries. Keys go to the system keyring, never the settings file.</p>
      <ul className="rows">
        {providers.map((p) => (
          <li key={p.provider.id}>
            <div className="min-w-0">
              <p>{p.provider.name}</p>
              <p className="small soft wrap-anywhere">
                {p.provider.base_url}
                {p.has_key && ", key saved"}
              </p>
            </div>
            <div className="acts justify-end">
              <KeyInput name={p.provider.name} onSave={(key) => run(commands.providerUpsert(p.provider, key), `Saved the key for ${p.provider.name}`)} />
              <Button onClick={() => run(commands.providerTest(p.provider.id).then((ms) => toast.push(`${p.provider.name} answered in ${ms} ms`)))}>Test</Button>
              {!p.preset && (
                <Action aria-label={`Delete ${p.provider.name}`} onClick={() => run(commands.providerDelete(p.provider.id))}>
                  Delete
                </Action>
              )}
            </div>
          </li>
        ))}
      </ul>
      <div className="mt-5 grid gap-3 sm:grid-cols-2">
        <Input aria-label="Service name" placeholder="Name" value={draft.name} onChange={(e) => setDraft({ ...draft, name: e.target.value })} />
        <Select aria-label="Service kind" value={draft.kind} onChange={(e) => setDraft({ ...draft, kind: e.target.value as ProviderKind })} className="w-full">
          <option value="OpenAiCompatible">OpenAI-compatible</option>
          <option value="Anthropic">Anthropic</option>
        </Select>
        <Input aria-label="Base URL" placeholder="https://…/v1" value={draft.base_url} onChange={(e) => setDraft({ ...draft, base_url: e.target.value })} />
        <Input aria-label="Default model" placeholder="Model" value={draft.model} onChange={(e) => setDraft({ ...draft, model: e.target.value })} />
        <Input aria-label="API key" type="password" placeholder="API key" value={draft.key} onChange={(e) => setDraft({ ...draft, key: e.target.value })} />
        <Button onClick={add} disabled={!draft.name || !draft.base_url} className="justify-self-start">
          Add a service
        </Button>
      </div>
    </section>
  );
}

function KeyInput({ name, onSave }: { name: string; onSave: (key: string) => void }) {
  const [key, setKey] = useState("");
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        if (key) onSave(key);
        setKey("");
      }}
    >
      <Input aria-label={`New API key for ${name}`} type="password" placeholder="Paste a key" value={key} onChange={(e) => setKey(e.target.value)} className="max-w-36" />
    </form>
  );
}

const RETENTION_DAYS: Record<Retention, number> = { Days7: 7, Days30: 30, Days90: 90, Forever: Infinity };

function RetentionConfirm({ count, onConfirm, onCancel }: { count: number; onConfirm: () => void; onCancel: () => void }) {
  return (
    <div role="alert" className="note bad">
      <p>This will delete {plural(count, "dictation")} now. Starred ones are kept.</p>
      <div className="acts">
        <Button variant="danger" onClick={onConfirm}>
          Delete {count}
        </Button>
        <Button onClick={onCancel}>Cancel</Button>
      </div>
    </div>
  );
}

function DangerZone() {
  const toast = useToast();
  const [confirm, setConfirm] = useState("");
  return (
    <section className="mt-10">
      <h2>Erase everything</h2>
      <p className="small soft mb-3">Deletes dictations, words, meetings and settings. Speech models stay. Type RESET to confirm.</p>
      <div className="acts">
        <Input aria-label="Type RESET" value={confirm} onChange={(e) => setConfirm(e.target.value)} placeholder="RESET" className="max-w-32" />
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
          Erase
        </Button>
      </div>
    </section>
  );
}

const jump = (id: string) => document.getElementById(id)?.scrollIntoView({ behavior: "smooth", block: "start" });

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

  if (!settings) return <p role="status" className="soft">Opening your settings…</p>;

  const commit = (path: string, v: unknown) => void save(setPath(settings, path, v));
  const change = (path: string, v: unknown) => {
    setPendingRetention(null);
    if (path !== "history.retention" || RETENTION_DAYS[v as Retention] >= RETENTION_DAYS[settings.history.retention]) return commit(path, v);
    commands.historyRetentionPreview(v as Retention).then(
      (count) => (count > 0 ? setPendingRetention({ value: v as Retention, count }) : commit(path, v)),
      (e) => toast.push(`Couldn't count your dictations: ${errorMessage(e)}`, { tone: "error" }),
    );
  };

  return (
    <>
      <h1 className="sr-only">Settings</h1>
      <nav aria-label="Sections" className="acts">
        {[...sections, { id: "providers", title: "AI services" }].map((s) => (
          <Action key={s.id} onClick={() => jump(s.id)}>
            {s.title}
          </Action>
        ))}
      </nav>
      {sections.map((s) => (
        <section key={s.id} id={s.id} className="mt-10 scroll-mt-6">
          <h2>{s.title}</h2>
          <p className="small soft mb-2">{s.lead}</p>
          {fields
            .filter((f) => f.section === s.id)
            .map((f) => (
              <Option key={f.path} data-field={f.path} label={f.label} help={f.help} wide={f.kind.type === "perApp" || (f.kind.type === "text" && f.kind.multiline)}>
                <Control field={f} settings={settings} lookups={lookups} onChange={(v) => change(f.path, v)} />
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
              </Option>
            ))}
          {s.id === "stt" && (
            <Option label="All speech models" help="Download another one, or use a file you already have.">
              <Link to="/settings/model" className="btn">
                Change
              </Link>
            </Option>
          )}
        </section>
      ))}
      <Providers providers={lookups.providers} reload={() => void providers.reload()} />
      <section className="mt-10">
        <h2 className="mb-2">Help</h2>
        <Option label="This computer" help="What works here, and how to fix what doesn't.">
          <Link to="/settings/computer" className="btn">
            Open
          </Link>
        </Option>
      </section>
      <DangerZone />
    </>
  );
}
