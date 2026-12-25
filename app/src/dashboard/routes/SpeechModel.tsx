import { useState } from "react";
import { Link, useLocation } from "react-router";
import { commands, events } from "@/lib/bindings";
import type { ModelRole, ModelRow_Serialize, ModelStatus } from "@/lib/bindings";
import { amount, bytes, engineLabel, eta, percent, plural } from "@/lib/format";
import { errorMessage, pickFile } from "@/lib/platform";
import { Action, Button, Progress, useToast } from "@/dashboard/components/ui";
import { OfflineNote, useOffline } from "@/dashboard/components/Offline";
import { useEvent, useLoad } from "@/dashboard/hooks";
import { languageName } from "@/dashboard/routes/settings/Languages";

/** The four most people choose from, in this order: the first model of each kind in the catalog. */
const SUGGESTED: Partial<Record<ModelRole, string>> = {
  Default: "Recommended",
  LowRam: "Smaller",
  Accurate: "Most accurate",
  Multilingual: "Most languages",
};
const HINT: Partial<Record<ModelRole, string>> = {
  LowRam: "For computers with little memory.",
  LowEnd: "For slow computers.",
};

type Listed = { row: ModelRow_Serialize; title: string };

function split(all: ModelRow_Serialize[]): { first: Listed[]; rest: Listed[] } {
  const speech = all.filter((r) => r.spec.family !== "Vad" && r.spec.family !== "Diarization");
  const first = Object.entries(SUGGESTED).flatMap(([role, title]) => {
    const row = speech.find((r) => r.spec.role === role);
    return row ? [{ row, title }] : [];
  });
  const others = speech.filter((r) => !first.some((f) => f.row === r)).map((row) => ({ row, title: row.spec.name }));
  return { first: [...others.filter((o) => o.row.selected), ...first], rest: others.filter((o) => !o.row.selected) };
}

function about({ row: { spec }, title }: Listed): string {
  const [one] = spec.languages;
  const known = spec.languages.length === 0 ? "" : spec.languages.length === 1 ? `Only ${languageName(one) ?? one}.` : `${plural(spec.languages.length, "language")}.`;
  return [title !== spec.name && `${spec.name}.`, HINT[spec.role], known, spec.gpu_recommended && "Slow without a graphics card.", spec.vocabulary && "Listens for your own words.", `${bytes(spec.bytes)}.`].filter(Boolean).join(" ");
}

/** Where the app sends a user who is set up but has no speech model it can use, as after an upgrade. */
export const NEEDS_MODEL = { needed: true };

export function SpeechModelPage() {
  const needed = (useLocation().state as Partial<typeof NEEDS_MODEL> | null)?.needed;
  const toast = useToast();
  const offline = useOffline();
  const { data, error, setData } = useLoad(() => commands.listModels());
  const engine = useLoad(() => commands.engineInfo());

  const setStatus = (id: string, status: ModelStatus) => setData((list) => list?.map((r) => (r.spec.id === id ? { ...r, status } : r)));
  useEvent(events.modelEvent, ({ id, status }) => {
    setStatus(id, status);
    void engine.reload();
  });

  const run = async (fn: () => Promise<unknown>, after?: () => void) => {
    try {
      await fn();
      after?.();
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };
  const on: Actions = {
    download: (id) => run(() => commands.downloadModel(id)),
    stop: (id) => run(() => commands.cancelDownload(id), () => setStatus(id, "Missing")),
    remove: (id) => run(() => commands.deleteModel(id), () => setStatus(id, "Missing")),
    use: (id) =>
      run(
        () => commands.selectModel(id),
        () => {
          setData((list) => list?.map((r) => ({ ...r, selected: r.spec.id === id })));
          void engine.reload();
        },
      ),
  };

  const importFile = async () => {
    const path = await pickFile("Use a model file", ["gguf", "bin"]);
    if (!path) return;
    await run(async () => {
      const row = await commands.importModelFile(path);
      setData((list) => [...(list ?? []), row]);
      toast.push(`Added ${row.spec.name}`);
    });
  };

  const { first, rest } = split(data ?? []);
  const ready = data?.some((r) => r.selected && r.status === "Ready");
  return (
    <>
      <p className="small">
        <Link to="/settings">Settings</Link>
      </p>
      <h1 className="mt-2 mb-2">Speech model</h1>
      <p className="soft">Models run on this computer. Your voice is never uploaded.</p>
      {needed && data && !ready && (
        <div role="status" className="note mt-5">
          <p>VoiceFlow needs a speech model before it can write. Download one here. Your settings and dictations are as you left them.</p>
        </div>
      )}
      {offline && (
        <div className="mt-4">
          <OfflineNote what="no speech model can be downloaded" />
        </div>
      )}
      {error && <p role="alert" className="alert mt-4">{error}</p>}
      {data && (
        <>
          <Models label="Suggested models" list={first} on={on} engine={engineLabel(engine.data)} />
          <details className="folded">
            <summary>Every model</summary>
            <Models label="Every model" list={rest} on={on} />
            <div className="acts mt-5">
              <Button onClick={() => void importFile()}>Use a model file…</Button>
              <span className="small soft">A GGUF or whisper.cpp file you already have.</span>
            </div>
          </details>
        </>
      )}
    </>
  );
}

type Actions = Record<"download" | "stop" | "remove" | "use", (id: string) => Promise<void>>;

function Models({ label, list, on, engine }: { label: string; list: Listed[]; on: Actions; engine?: string }) {
  return (
    <ul className={engine ? "rows mt-6" : "rows"} aria-label={label}>
      {list.map((m) => (
        <Model key={m.row.spec.id} listed={m} on={on} engine={engine} />
      ))}
    </ul>
  );
}

function Model({ listed, on, engine }: { listed: Listed; on: Actions; engine?: string }) {
  const { spec, status, selected } = listed.row;
  const offline = useOffline();
  const [sure, setSure] = useState(false);
  const downloading = typeof status === "object" ? status.Downloading : undefined;
  const failed = typeof status === "object" ? status.Failed : undefined;
  const progress = downloading && amount(downloading.done, downloading.total);

  return (
    <li data-testid={`model-${spec.id}`}>
      <div className="min-w-0">
        <p>{listed.title}</p>
        <p className="small soft">{about(listed)}</p>
        {selected && status === "Ready" && engine && (
          <p className="small soft" data-testid="engine-backend">
            {engine}
          </p>
        )}
      </div>
      <div className="acts justify-end">
        {selected && status === "Ready" && <span>In use</span>}
        {offline && (status === "Missing" || failed) && <span className="small soft">No download while offline</span>}
        {!offline && status === "Missing" && (
          <Button aria-label={`Download ${spec.name}`} onClick={() => void on.download(spec.id)}>
            Download
          </Button>
        )}
        {downloading && (
          <Button aria-label={`Stop downloading ${spec.name}`} onClick={() => void on.stop(spec.id)}>
            Stop
          </Button>
        )}
        {!offline && failed && (
          <Button aria-label={`Try again to download ${spec.name}`} onClick={() => void on.download(spec.id)}>
            Try again
          </Button>
        )}
        {status === "Ready" && !selected && !sure && (
          <>
            <Action aria-label={`Delete ${spec.name}`} onClick={() => setSure(true)}>
              Delete
            </Action>
            <Button aria-label={`Use ${spec.name}`} onClick={() => void on.use(spec.id)}>
              Use
            </Button>
          </>
        )}
        {sure && status === "Ready" && (
          <>
            <Button
              variant="danger"
              autoFocus
              onClick={() => {
                setSure(false);
                void on.remove(spec.id);
              }}
            >
              Delete {bytes(spec.bytes)}
            </Button>
            <Action onClick={() => setSure(false)}>Cancel</Action>
          </>
        )}
      </div>
      {downloading && (
        <div className="wide mt-2 grid gap-1">
          <Progress value={percent(downloading.done, downloading.total)} label={`Downloading ${spec.name}`} />
          <p className="small soft num">{[progress, eta(downloading.done, downloading.total, downloading.bps) || "starting"].join(", ")}</p>
        </div>
      )}
      {failed && <p className="wide small alert">The download failed: {failed.error}</p>}
    </li>
  );
}
