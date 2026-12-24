import { Link } from "react-router";
import { commands, events } from "@/lib/bindings";
import type { ModelFamily, ModelRole, ModelRow_Serialize, ModelStatus } from "@/lib/bindings";
import { bytes, engineLabel, eta, percent, rate } from "@/lib/format";
import { errorMessage, pickFile } from "@/lib/platform";
import { Action, Button, Empty, Progress, useToast } from "@/dashboard/components/ui";
import { useEvent, useLoad } from "@/dashboard/hooks";

const roleLabels: Record<ModelRole, string> = {
  Default: "Recommended",
  LowRam: "For little memory",
  LowEnd: "For slower computers",
  Accurate: "Most accurate",
  Multilingual: "Most languages",
  Dictionary: "Knows your words",
  Aux: "Helper",
};

const familyLabels: Record<ModelFamily, string> = {
  CohereTranscribe: "Cohere Transcribe",
  Parakeet: "Parakeet",
  Whisper: "Whisper",
  Diarization: "Diarization",
  Vad: "VAD",
  Qwen3Asr: "Qwen3-ASR",
  GigaAm: "GigaAM",
};

export function ModelsPage() {
  const toast = useToast();
  const { data, error, setData } = useLoad(() => commands.listModels());
  const engine = useLoad(() => commands.engineInfo());
  const rows = data ?? [];

  const patch = (id: string, fn: (row: ModelRow_Serialize) => ModelRow_Serialize) =>
    setData((list) => (list ?? []).map((r) => (r.spec.id === id ? fn(r) : r)));
  const select = (id: string) => {
    setData((list) => (list ?? []).map((r) => ({ ...r, selected: r.spec.id === id })));
    void engine.reload();
  };

  useEvent(events.modelEvent, ({ id, status }) => {
    patch(id, (r) => ({ ...r, status }));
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

  const importFile = async () => {
    const path = await pickFile("Import model", ["gguf", "bin"]);
    if (!path) return;
    await run(
      () => commands.importModelFile(path).then((row) => setData((list) => [...(list ?? []), row])),
      () => toast.push(`Imported ${path.split("/").pop()}`),
    );
  };

  const speech = rows.filter((r) => r.spec.family !== "Vad" && r.spec.family !== "Diarization");
  const helpers = rows.filter((r) => r.spec.family === "Vad" || r.spec.family === "Diarization");

  return (
    <>
      <p className="small">
        <Link to="/settings">Settings</Link>
      </p>
      <div className="head mt-2 mb-2">
        <h1>Speech model</h1>
        <Button onClick={() => void importFile()}>Use a model file</Button>
      </div>
      <p className="soft">Models run on this computer. Download one once and it works offline.</p>
      <p className="mt-2 mb-8" data-testid="engine-backend">
        {engine.data ? `${rows.find((r) => r.spec.id === engine.data?.model)?.spec.name ?? engine.data.model}: ` : ""}
        {engineLabel(engine.data)}
      </p>
      {error && <p role="alert" className="alert mb-4">{error}</p>}
      {data && rows.length === 0 && <Empty title="No models to choose from.">Use a model file to get started.</Empty>}
      {speech.length > 0 && <ModelGroup title="For writing down speech" rows={speech} run={run} patch={patch} select={select} />}
      {helpers.length > 0 && <ModelGroup title="Helpers" rows={helpers} run={run} patch={patch} select={select} />}
    </>
  );
}

type Run = (fn: () => Promise<unknown>, after?: () => void) => Promise<void>;
type Patch = (id: string, fn: (row: ModelRow_Serialize) => ModelRow_Serialize) => void;

function ModelGroup({ title, rows, run, patch, select }: { title: string; rows: ModelRow_Serialize[]; run: Run; patch: Patch; select: (id: string) => void }) {
  return (
    <section className="mb-10">
      <h2 className="mb-3">{title}</h2>
      <ul className="rows">
        {rows.map((row) => (
          <ModelItem key={row.spec.id} row={row} run={run} patch={patch} select={select} />
        ))}
      </ul>
    </section>
  );
}

function ModelItem({ row, run, patch, select }: { row: ModelRow_Serialize; run: Run; patch: Patch; select: (id: string) => void }) {
  const { spec, status, selected } = row;
  const setStatus = (s: ModelStatus) => patch(spec.id, (r) => ({ ...r, status: s }));
  const download = () => run(() => commands.downloadModel(spec.id));
  const downloading = typeof status === "object" ? status.Downloading : undefined;
  const failed = typeof status === "object" ? status.Failed : undefined;

  return (
    <li data-testid={`model-${spec.id}`}>
      <div className="min-w-0">
        <p>{spec.name}</p>
        <p className="small soft">
          {[roleLabels[spec.role], familyLabels[spec.family], bytes(spec.bytes), spec.gpu_recommended && "best with a graphics card", spec.vocabulary && "knows your words"].filter(Boolean).join(", ")}
        </p>
        {spec.languages.length > 0 && <p className="small soft wrap-anywhere">Languages: {spec.languages.join(", ")}</p>}
      </div>
      <div className="acts justify-end">
        {selected && <span>In use</span>}
        {status === "Missing" && <Button onClick={download}>Download</Button>}
        {downloading && <Button onClick={() => run(() => commands.cancelDownload(spec.id), () => setStatus("Missing"))}>Stop</Button>}
        {status === "Ready" && !selected && spec.family !== "Vad" && spec.family !== "Diarization" && (
          <Button onClick={() => run(() => commands.selectModel(spec.id), () => select(spec.id))}>Use</Button>
        )}
        {status === "Ready" && !selected && (
          <Action aria-label={`Delete ${spec.name}`} onClick={() => run(() => commands.deleteModel(spec.id), () => setStatus("Missing"))}>
            Delete
          </Action>
        )}
        {failed && <Button onClick={download}>Try again</Button>}
      </div>
      {downloading && (
        <div className="wide mt-2 grid gap-1">
          <Progress value={percent(downloading.done, downloading.total)} label={`Downloading ${spec.name}`} />
          <p className="small soft num">
            {[`${percent(downloading.done, downloading.total)}%`, downloading.bps > 0 ? rate(downloading.bps) : "starting", eta(downloading.done, downloading.total, downloading.bps)].filter(Boolean).join(", ")}
          </p>
        </div>
      )}
      {failed && <p className="wide small alert">The download failed: {failed.error}</p>}
    </li>
  );
}
