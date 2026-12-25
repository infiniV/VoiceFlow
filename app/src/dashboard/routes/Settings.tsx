import { useEffect, useRef, useState } from "react";
import type { ReactNode } from "react";
import { Link, useLocation } from "react-router";
import { commands, events } from "@/lib/bindings";
import type { EngineInfo, OverlayPosition, Retention, Settings_Deserialize, Settings_Serialize, Theme } from "@/lib/bindings";
import { bytes, chordLabel, plural } from "@/lib/format";
import { getPath, setPath } from "@/lib/merge";
import { errorMessage } from "@/lib/platform";
import { ChordInput } from "@/dashboard/components/ChordInput";
import { Action, Button, Input, Keys, Option, Select, Switch, useToast } from "@/dashboard/components/ui";
import { useEvent, useLoad } from "@/dashboard/hooks";
import { useSettings } from "@/dashboard/settings";
import { useV1 } from "@/dashboard/v1";
import { fields, groups, matches, rows } from "@/dashboard/routes/settingsFields";
import type { Row, RowId } from "@/dashboard/routes/settingsFields";
import { Apps } from "@/dashboard/routes/settings/Apps";
import { Erase } from "@/dashboard/routes/settings/Erase";
import { Languages } from "@/dashboard/routes/settings/Languages";
import { Microphone, micIsGone } from "@/dashboard/routes/settings/Microphone";
import { MicTest } from "@/dashboard/routes/settings/MicTest";
import { useKeys } from "@/dashboard/routes/settings/keys";
import type { KeyField } from "@/dashboard/routes/settings/keys";
import { Rewrite } from "@/dashboard/routes/settings/Rewrite";
import { Updates } from "@/dashboard/routes/settings/Updates";

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

const RETENTION: [Retention, string, number][] = [
  ["Days7", "7 days", 7],
  ["Days30", "30 days", 30],
  ["Days90", "90 days", 90],
  ["Forever", "Always", Infinity],
];
const daysOf = (r: Retention) => RETENTION.find(([v]) => v === r)![2];

/** Stored choices the app still follows although it now has its own answer. */
const olderChoices = (s: Settings_Serialize) => fields.flatMap((f) => (f.as === "automatic" && f.kept && !same(getPath(s, f.path), f.kept.auto) ? [{ path: f.path, says: f.kept.says, auto: f.kept.auto }] : []));

function whereItRuns(engine: EngineInfo | null | undefined): string {
  if (!engine) return "";
  return engine.backend.startsWith("cpu") ? ", on the processor" : ", on your graphics card";
}

function Choice<T extends string>({ label, value, options, onChange }: { label: string; value: T; options: (readonly [T, string, ...unknown[]])[]; onChange: (v: T) => void }) {
  return (
    <Select aria-label={label} value={value} onChange={(e) => onChange(e.target.value as T)}>
      {options.map(([v, name]) => (
        <option key={v} value={v}>
          {name}
        </option>
      ))}
    </Select>
  );
}

export function SettingsPage() {
  const { settings, save } = useSettings();
  if (!settings) return <p role="status" className="soft">Opening your settings…</p>;
  return <Page settings={settings} save={save} />;
}

function Page({ settings: s, save }: { settings: Settings_Serialize; save: (p: Settings_Deserialize) => Promise<Settings_Serialize | null> }) {
  const toast = useToast();
  const from = useLocation().state as { rare?: boolean } | null;
  const [query, setQuery] = useState("");
  const [rare, setRare] = useState(from?.rare ?? false);
  const [testing, setTesting] = useState(false);
  const [shorter, setShorter] = useState<{ value: Retention; count: number } | null>(null);
  const search = useRef<HTMLInputElement>(null);
  const devices = useLoad(() => commands.listDevices());
  const models = useLoad(() => commands.listModels());
  const engine = useLoad(() => commands.engineInfo());
  useEvent(events.modelEvent, () => void engine.reload());
  const report = useLoad(() => commands.getCapabilities());
  useEvent(events.capabilitiesEvent, (r) => report.setData(r));
  const v1 = useV1();

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const typing = e.target instanceof HTMLElement && e.target.matches("input:not([type=checkbox]), textarea, select");
      const asked = (e.key === "/" && !typing && !e.ctrlKey && !e.metaKey && !e.altKey) || (e.key === "f" && (e.ctrlKey || e.metaKey));
      if (!asked || e.defaultPrevented) return;
      e.preventDefault();
      search.current?.focus();
      search.current?.select();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const searching = query.trim() !== "";
  const older = olderChoices(s);
  const here = (r: Row) => (r.id === "older" ? older.length > 0 : r.id !== "v1" || v1.waiting);
  const shown = (r: Row) => here(r) && (!searching || matches(r.id, query));

  const { hold, toggle } = s.hotkeys;
  const { setKey, setTalk } = useKeys(s, save, report.reload);
  const step = report.data?.rows.find((r) => r.capability === "hotkey" && r.state !== "Ok" && r.fix);

  const paste = report.data?.rows.find((r) => r.capability === "paste" && r.state === "Missing");

  const setRetention = async (value: Retention) => {
    setShorter(null);
    if (daysOf(value) < daysOf(s.history.retention)) {
      try {
        const count = await commands.historyRetentionPreview(value);
        if (count > 0) return setShorter({ value, count });
      } catch (e) {
        return toast.push(`Couldn't count your dictations: ${errorMessage(e)}`, { tone: "error" });
      }
    }
    void save({ history: { retention: value } });
  };

  const dropOlder = async () => {
    const patch = (value: (o: (typeof older)[number]) => unknown) => older.reduce<Settings_Deserialize>((p, o) => setPath(p, o.path, value(o)), {});
    const back = patch((o) => getPath(s, o.path));
    if (await save(patch((o) => o.auto))) toast.push("VoiceFlow decides these now.", { action: { label: "Undo", run: () => void save(back) } });
  };

  const copyV1 = async () => {
    const { ok, says } = await v1.copy();
    toast.push(says, { tone: ok ? "default" : "error" });
  };

  const model = models.data?.find((m) => m.spec.id === s.stt.model);
  const gone = micIsGone(s, devices.data);

  const row = (id: RowId) => {
    const def = rows.find((r) => r.id === id)!;
    return { label: def.label, help: def.help, hidden: !shown(def) };
  };
  const plain = (id: RowId, control: ReactNode, more: { help?: ReactNode; below?: ReactNode } = {}) => (
    <Option key={id} data-row={id} {...row(id)} {...more} help={more.help ?? row(id).help}>
      {control}
    </Option>
  );
  const toggleRow = (id: RowId, checked: boolean, patch: (v: boolean) => Settings_Deserialize) => plain(id, <Switch label={row(id).label} checked={checked} onChange={(v) => void save(patch(v))} />);
  const keyRow = (id: RowId, field: KeyField) => plain(id, <ChordInput label={row(id).label} value={s.hotkeys[field]} onChange={(c) => void setKey(field, c)} />);

  const draw: Record<RowId, () => ReactNode> = {
    talk: () =>
      plain("talk", <ChordInput required label="Talk" value={hold ?? toggle} onChange={setTalk} />, {
        help: !hold && toggle ? "Tap it to start and tap it again to finish." : undefined,
        below: (step || (hold && toggle)) && (
          <div className="grid gap-2">
            {step && (
              <p className="small">
                Your desktop needs one change for this key. <Link to="/settings/computer">See how</Link>
              </p>
            )}
            {hold && toggle && (
              <div className="acts small">
                <span className="inline-flex flex-wrap items-center gap-2">
                  <Keys chord={toggle} /> also works, tapped to start and again to finish.
                </span>
                <Action aria-label={`Stop using ${chordLabel(toggle)}`} onClick={() => void setKey("toggle", null)}>
                  Remove
                </Action>
              </div>
            )}
          </div>
        ),
      }),
    fix: () => keyRow("fix", "fix_last"),

    microphone: () =>
      plain(
        "microphone",
        <>
          <Microphone settings={s} devices={devices.data} onPick={(input) => void save({ audio: { input } })} />
          <Button aria-pressed={testing} onClick={() => setTesting(!testing)}>
            {testing ? "Stop" : "Test"}
          </Button>
        </>,
        { help: gone ? <span className="alert">The one you picked isn't connected.</span> : undefined, below: testing && <MicTest onFail={() => setTesting(false)} /> },
      ),
    languages: () => <Languages key="languages" {...row("languages")} settings={s} model={model} save={(p) => void save(p)} onKey={(c) => void setKey("language_hold", c)} />,
    model: () =>
      plain(
        "model",
        <Link to="/settings/model" className="btn" aria-label="Change the speech model">
          Change
        </Link>,
        { help: model && (model.status === "Ready" ? `${model.spec.name}, ${bytes(model.spec.bytes)}${engine.data?.model === model.spec.id ? whereItRuns(engine.data) : ""}.` : <span className="alert">{model.spec.name} isn't downloaded yet.</span>) },
      ),

    fillers: () => toggleRow("fillers", s.text.fillers, (fillers) => ({ text: { fillers } })),
    commands: () => toggleRow("commands", s.text.spoken_punctuation || s.text.scratch_that, (v) => ({ text: { spoken_punctuation: v, scratch_that: v } })),
    rewrite: () => <Rewrite key="rewrite" {...row("rewrite")} settings={s} save={save} />,

    sounds: () => toggleRow("sounds", s.audio.cues, (cues) => ({ audio: { cues } })),
    login: () => toggleRow("login", s.general.launch_at_login, (launch_at_login) => ({ general: { launch_at_login } })),
    look: () =>
      plain(
        "look",
        <Choice<Theme>
          label="Look"
          value={s.ui.theme}
          options={[
            ["System", "Same as the system"],
            ["Light", "Light"],
            ["Dark", "Dark"],
          ]}
          onChange={(theme) => void save({ ui: { theme } })}
        />,
      ),
    retention: () =>
      plain("retention", <Choice<Retention> label="Keep dictations for" value={shorter?.value ?? s.history.retention} options={RETENTION} onChange={(v) => void setRetention(v)} />, {
        below: shorter && (
          <div role="alert" className="note bad">
            <p>This will delete {plural(shorter.count, "dictation")} now. Starred ones stay.</p>
            <div className="acts">
              <Button
                variant="danger"
                onClick={() => {
                  setShorter(null);
                  void save({ history: { retention: shorter.value } });
                }}
              >
                Delete {shorter.count}
              </Button>
              <Button onClick={() => setShorter(null)}>Cancel</Button>
            </div>
          </div>
        ),
      }),
    live: () =>
      plain("live", <Switch label={row("live").label} checked={s.ui.live_words} onChange={(live_words) => void save({ ui: { live_words } })} />, {
        help: s.ui.overlay ? row("live").help : "The pill is off, so there is nowhere to show them.",
      }),
    recordings: () => toggleRow("recordings", s.history.keep_audio, (keep_audio) => ({ history: { keep_audio } })),
    updates: () => <Updates key="updates" {...row("updates")} on={s.general.updates} offline={s.general.offline} onChange={(updates) => void save({ general: { updates } })} />,
    offline: () => toggleRow("offline", s.general.offline, (offline) => ({ general: { offline } })),

    paste: () => keyRow("paste", "paste_last"),
    pill: () =>
      plain(
        "pill",
        <Choice<OverlayPosition | "Never">
          label="Show the pill"
          value={s.ui.overlay ? s.ui.overlay_position : "Never"}
          options={[
            ["Bottom", "Bottom of the screen"],
            ["Top", "Top of the screen"],
            ["Never", "Never"],
          ]}
          onChange={(v) => void save({ ui: v === "Never" ? { overlay: false } : { overlay: true, overlay_position: v } })}
        />,
      ),
    space: () => toggleRow("space", s.output.append_space, (append_space) => ({ output: { append_space } })),
    apps: () =>
      plain("apps", <Button onClick={() => void save({ output: { per_app: [...s.output.per_app, { app: "", chord: null, cleanup: null, style: null }] } })}>Add an app</Button>, {
        below: s.output.per_app.length > 0 && <Apps value={s.output.per_app} onChange={(per_app) => void save({ output: { per_app } })} />,
      }),
    older: () =>
      plain("older", <Button onClick={() => void dropOlder()}>Let VoiceFlow decide</Button>, {
        help: "VoiceFlow works these out by itself now, but it still does what you chose:",
        below: (
          <ul className="small">
            {older.map((o) => (
              <li key={o.path}>{o.says}</li>
            ))}
          </ul>
        ),
      }),
    v1: () =>
      plain(
        "v1",
        <Button disabled={v1.copying} onClick={() => void copyV1()}>
          {v1.copying ? "Copying…" : "Copy"}
        </Button>,
      ),
    computer: () =>
      plain(
        "computer",
        <Link to="/settings/computer" className="btn" aria-label="Open This computer">
          Open
        </Link>,
      ),
    setup: () =>
      plain(
        "setup",
        <Link to="/onboarding" className="btn" aria-label="Start setup again">
          Start
        </Link>,
      ),
    erase: () => <Erase key="erase" {...row("erase")} />,
  };

  return (
    <>
      <h1 className="sr-only">Settings</h1>
      <Input
        ref={search}
        type="search"
        aria-label="Find a setting"
        placeholder="Find a setting"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") setQuery("");
        }}
      />
      {!searching && paste && (
        <p className="small mt-6">
          {paste.why} <Link to="/settings/computer">See what to do</Link>
        </p>
      )}
      {searching && !rows.some(shown) && (
        <p role="status" className="soft mt-8">
          No setting matches “{query.trim()}”.
        </p>
      )}
      {groups.map(({ id, title }) => {
        const mine = rows.filter((r) => r.group === id && here(r));
        const hidden = !mine.some(shown);
        const list = mine.map((r) => draw[r.id]());
        return id !== "rare" ? (
          <section key={id} hidden={hidden} className="group" aria-label={title}>
            <h2>{title}</h2>
            {list}
          </section>
        ) : (
          <details key={id} hidden={hidden} className="folded" open={rare || searching}>
            <summary
              onClick={(e) => {
                e.preventDefault();
                // A search holds it open.
                if (!searching) setRare(!rare);
              }}
            >
              {title}
            </summary>
            {list}
          </details>
        );
      })}
    </>
  );
}
