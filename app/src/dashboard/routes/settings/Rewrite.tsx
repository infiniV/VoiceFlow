import { useState } from "react";
import { commands } from "@/lib/bindings";
import type { ProviderRow_Serialize, Settings_Deserialize, Settings_Serialize, Style } from "@/lib/bindings";
import { errorMessage } from "@/lib/platform";
import { Action, Button, Field, Input, Option, Select, Switch, useToast } from "@/dashboard/components/ui";
import { OfflineNote } from "@/dashboard/components/Offline";
import { useLoad } from "@/dashboard/hooks";
import { pickModel } from "@/dashboard/routes/settings/pickModel";
import { TextField } from "@/dashboard/routes/settings/TextField";

const STYLES: [Style, string][] = [
  ["Natural", "Tidy, in my own words"],
  ["Formal", "Formal"],
  ["Casual", "Casual"],
  ["Code", "For code and commands"],
];
const NEW = "+";

const isLocal = (url: string) => /^https?:\/\/(localhost|127\.|\[::1\])/.test(url);
const needsKey = (p: ProviderRow_Serialize) => p.preset && !p.has_key && !isLocal(p.provider.base_url);

type Answer = { busy: true } | { ok: boolean; says: string };
type Save = (patch: Settings_Deserialize) => Promise<Settings_Serialize | null>;

/** The row that sends text to an AI service, and under it everything about that service. */
export function Rewrite({ settings, save, ...rest }: { settings: Settings_Serialize; save: Save; label: string; hidden: boolean }) {
  const toast = useToast();
  const { data, reload } = useLoad(() => commands.providersList());
  const [adding, setAdding] = useState(false);
  const [newKey, setNewKey] = useState(false);
  const [answer, setAnswer] = useState<Answer | null>(null);
  const c = settings.text.cleanup;
  const { offline } = settings.general;
  const services = data ?? [];
  const row = services.find((p) => p.provider.id === c.provider);
  const name = row?.provider.name ?? c.provider;
  const cleanup = (patch: NonNullable<Settings_Deserialize["text"]>["cleanup"]) => save({ text: { cleanup: patch } });

  /** Finds a model the service really has, keeps it, and asks for a short answer. No dictated text is sent. */
  const check = async ({ provider: p }: Pick<ProviderRow_Serialize, "provider">, stored: string) => {
    // The panel says why.
    if (offline) return;
    setAnswer({ busy: true });
    try {
      let model = stored;
      if (stored || !p.default_model) {
        const ids = await commands.providerModels(p.id).catch((e) => {
          if (p.default_model || stored) return null;
          throw e;
        });
        if (ids && !ids.includes(stored)) model = p.default_model ? "" : (pickModel(ids) ?? "");
        if (!model && !p.default_model) return setAnswer({ ok: false, says: `${p.name} answered, but it has no model that can write text. Add one there, then check again.` });
      }
      if (model !== stored) await cleanup({ model });
      await commands.providerTest(p.id);
      setAnswer({ ok: true, says: `${p.name} answered. Rewriting adds a short wait to each dictation.` });
    } catch (e) {
      setAnswer({ ok: false, says: `${p.name} didn't answer. ${errorMessage(e)}` });
    }
  };

  const pick = async (id: string) => {
    setAdding(id === NEW);
    setNewKey(false);
    setAnswer(null);
    if (id === NEW) return;
    // A model name belongs to one service, so the old one never goes to the next.
    const saved = await cleanup({ provider: id || null, model: "" });
    const next = services.find((p) => p.provider.id === id);
    if (saved && next && !needsKey(next)) await check(next, "");
  };

  const saveKey = async (p: ProviderRow_Serialize, key: string) => {
    try {
      await commands.providerUpsert(p.provider, key);
    } catch (e) {
      return toast.push(`The key wasn't saved: ${errorMessage(e)}`, { tone: "error" });
    }
    setNewKey(false);
    await reload();
    await check(p, c.model);
  };

  const add = async (draft: { name: string; url: string; key: string }) => {
    const slug = draft.name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "service";
    let id = slug;
    for (let n = 2; services.some((p) => p.provider.id === id); n++) id = `${slug}-${n}`;
    const provider = { id, kind: "OpenAiCompatible" as const, name: draft.name, base_url: draft.url, default_model: null };
    try {
      await commands.providerUpsert(provider, draft.key || null);
    } catch (e) {
      return toast.push(`${draft.name} wasn't added: ${errorMessage(e)}`, { tone: "error" });
    }
    await reload();
    setAdding(false);
    if (await cleanup({ provider: id, model: "" })) await check({ provider }, "");
  };

  const remove = async (p: ProviderRow_Serialize) => {
    try {
      await commands.providerDelete(p.provider.id);
      setAnswer(null);
      await cleanup({ provider: null, model: "" });
      await reload();
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };

  const help = !c.enabled
    ? "Off. Your text stays on this computer."
    : offline
      ? "Paused while VoiceFlow stays offline. Your text stays on this computer."
    : row && isLocal(row.provider.base_url)
      ? `Your text goes to ${name}, on this computer.`
      : `Your text, not your voice, is sent to ${name ?? "the service you pick"}.`;

  const panel = c.enabled && (
    <div className="grid gap-4">
      <div className="grid gap-4 sm:grid-cols-2">
        <Field label="Service">
          <Select value={adding ? NEW : (c.provider ?? "")} onChange={(e) => void pick(e.target.value)} className="w-full">
            <option value="">None yet</option>
            {c.provider && !row && <option value={c.provider}>{c.provider}</option>}
            {services.map(({ provider: p }) => (
              <option key={p.id} value={p.id}>
                {p.name}
                {isLocal(p.base_url) && ", on this computer"}
              </option>
            ))}
            <option value={NEW}>Another address…</option>
          </Select>
        </Field>
        <Field label="How it should read">
          <Select value={c.style} onChange={(e) => void cleanup({ style: e.target.value as Style })} className="w-full">
            {STYLES.map(([value, label]) => (
              <option key={value} value={value}>
                {label}
              </option>
            ))}
          </Select>
        </Field>
      </div>
      {adding ? (
        <NewService onAdd={add} onCancel={() => setAdding(false)} />
      ) : !row ? (
        <p role="status" className="small soft">
          Pick a service to start.
        </p>
      ) : needsKey(row) || newKey ? (
        <KeyForm name={row.provider.name} first={!row.has_key} onSave={(key) => saveKey(row, key)} onCancel={newKey ? () => setNewKey(false) : undefined} />
      ) : (
        <div className="grid gap-2">
          {offline && <OfflineNote here id="rewrite-offline" what="your text is written down as you said it, and nothing is sent" />}
          {answer && !offline && (
            <p role="status" className={"ok" in answer && !answer.ok ? "small alert wrap-anywhere" : "small soft"}>
              {"busy" in answer ? `Asking ${name}…` : answer.says}
            </p>
          )}
          <div className="acts">
            <Button disabled={offline || (!!answer && "busy" in answer)} aria-describedby={offline ? "rewrite-offline" : undefined} onClick={() => void check(row, c.model)}>
              Check
            </Button>
            {!isLocal(row.provider.base_url) && <Action onClick={() => setNewKey(true)}>Change the key</Action>}
            {!row.preset && <Action onClick={() => void remove(row)}>Remove {name}</Action>}
          </div>
        </div>
      )}
      <Field label="Anything else it should do">
        <TextField multiline label="Anything else it should do" value={c.instruction} placeholder="Keep it short. Never use exclamation marks." onCommit={(instruction) => void cleanup({ instruction })} />
      </Field>
    </div>
  );

  return (
    <Option data-row="rewrite" {...rest} help={help} below={panel}>
      <Switch label={rest.label} checked={c.enabled} onChange={(enabled) => void cleanup({ enabled })} />
    </Option>
  );
}

function KeyForm({ name, first, onSave, onCancel }: { name: string; first: boolean; onSave: (key: string) => Promise<void>; onCancel?: () => void }) {
  const [key, setKey] = useState("");
  return (
    <form
      className="grid gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        if (key.trim()) void onSave(key.trim());
      }}
    >
      <p className="small soft">{first ? `${name} needs a key. Make one in your account there and paste it here.` : `Paste the new key from ${name}.`} It is kept with your system's saved passwords.</p>
      <div className="acts">
        <Input aria-label={`Key from ${name}`} type="password" autoComplete="off" value={key} onChange={(e) => setKey(e.target.value)} className="max-w-72" />
        <Button type="submit" disabled={!key.trim()}>
          Save the key
        </Button>
        {onCancel && <Action onClick={onCancel}>Cancel</Action>}
      </div>
    </form>
  );
}

function NewService({ onAdd, onCancel }: { onAdd: (draft: { name: string; url: string; key: string }) => Promise<void>; onCancel: () => void }) {
  const [draft, setDraft] = useState({ name: "", url: "", key: "" });
  const ready = draft.name.trim() !== "" && /^https?:\/\/\S+$/.test(draft.url.trim());
  const set = (k: keyof typeof draft) => (e: { target: { value: string } }) => setDraft({ ...draft, [k]: e.target.value });
  return (
    <form
      className="grid gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        if (ready) void onAdd({ name: draft.name.trim(), url: draft.url.trim(), key: draft.key.trim() });
      }}
    >
      <p className="small soft">Any service that works like OpenAI's. Its help pages call the address “base URL”.</p>
      <div className="grid gap-4 sm:grid-cols-2">
        <Field label="Name">
          <Input value={draft.name} onChange={set("name")} />
        </Field>
        <Field label="Web address">
          <Input value={draft.url} onChange={set("url")} placeholder="https://" />
        </Field>
        <Field label="Key, if it needs one">
          <Input type="password" autoComplete="off" value={draft.key} onChange={set("key")} />
        </Field>
      </div>
      <div className="acts">
        <Button type="submit" disabled={!ready}>
          Add
        </Button>
        <Action onClick={onCancel}>Cancel</Action>
      </div>
    </form>
  );
}
