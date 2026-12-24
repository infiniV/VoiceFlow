import { Download, FileUp, RotateCw, Trash2, X } from "lucide-react";
import { commands, events } from "@/lib/bindings";
import type { ModelFamily, ModelRole, ModelRow_Serialize, ModelStatus } from "@/lib/bindings";
import { bytes, engineLabel, eta, percent, rate } from "@/lib/format";
import { errorMessage, pickFile } from "@/lib/platform";
import { Badge, Button, Empty, IconButton, PageHeader, Panel, Progress, useToast } from "@/dashboard/components/ui";
import { useEvent, useLoad } from "@/dashboard/hooks";

const roleLabels: Record<ModelRole, string> = {
  Default: "Recommended",
  LowRam: "Low RAM",
  LowEnd: "Low-end CPU",
  Accurate: "Most accurate",
  Multilingual: "Multilingual",
  Dictionary: "Dictionary",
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
    <div className="enter">
      <PageHeader
        title="Models"
        lead="Everything runs on this machine. Download a model once and it works offline."
        actions={
          <Button onClick={importFile}>
            <FileUp size={15} />
            Import file
          </Button>
        }
      />
      {error && <p className="mb-4 text-sm text-danger">{error}</p>}
      <p className="mb-6 text-sm" data-testid="engine-backend">
        {engine.data ? `${rows.find((r) => r.spec.id === engine.data?.model)?.spec.name ?? engine.data.model}: ` : ""}
        {engineLabel(engine.data)}
      </p>
      {data && rows.length === 0 && <Empty title="No models in the catalog">Import a model file to get started.</Empty>}
      {speech.length > 0 && <ModelGroup title="Speech to text" rows={speech} run={run} patch={patch} select={select} />}
      {helpers.length > 0 && <ModelGroup title="Helpers" rows={helpers} run={run} patch={patch} select={select} />}
    </div>
  );
}

type Run = (fn: () => Promise<unknown>, after?: () => void) => Promise<void>;
type Patch = (id: string, fn: (row: ModelRow_Serialize) => ModelRow_Serialize) => void;

function ModelGroup({ title, rows, run, patch, select }: { title: string; rows: ModelRow_Serialize[]; run: Run; patch: Patch; select: (id: string) => void }) {
  return (
    <section className="mb-8">
      <h2 className="mb-3 text-sm font-medium">{title}</h2>
      <Panel className="divide-y divide-line">
        {rows.map((row) => (
          <ModelItem key={row.spec.id} row={row} run={run} patch={patch} select={select} />
        ))}
      </Panel>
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
    <div className="px-5 py-4" data-testid={`model-${spec.id}`}>
      <div className="flex flex-wrap items-center gap-4">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <span className="font-medium">{spec.name}</span>
            <Badge tone="muted">{spec.role === "Default" ? "Recommended" : roleLabels[spec.role]}</Badge>
            {spec.gpu_recommended && <Badge tone="muted">GPU</Badge>}
            {selected && <Badge>In use</Badge>}
          </div>
          <p className="mt-1 text-xs text-muted">
            {familyLabels[spec.family]} · {bytes(spec.bytes)}
            {spec.languages.length > 0 && ` · ${spec.languages.join(", ")}`}
            {spec.vocabulary ? " · custom vocabulary" : ""}
          </p>
        </div>
        <div className="flex items-center gap-2">
          {status === "Missing" && (
            <Button size="sm" onClick={download}>
              <Download size={13} />
              Download
            </Button>
          )}
          {downloading && (
            <Button size="sm" variant="ghost" onClick={() => run(() => commands.cancelDownload(spec.id), () => setStatus("Missing"))}>
              <X size={13} />
              Cancel
            </Button>
          )}
          {status === "Ready" && !selected && spec.family !== "Vad" && spec.family !== "Diarization" && (
            <Button size="sm" onClick={() => run(() => commands.selectModel(spec.id), () => select(spec.id))}>
              Use
            </Button>
          )}
          {status === "Ready" && !selected && (
            <IconButton label={`Delete ${spec.name}`} onClick={() => run(() => commands.deleteModel(spec.id), () => setStatus("Missing"))}>
              <Trash2 size={15} />
            </IconButton>
          )}
          {failed && (
            <Button size="sm" onClick={download}>
              <RotateCw size={13} />
              Retry
            </Button>
          )}
        </div>
      </div>
      {downloading && (
        <div className="mt-3 flex items-center gap-4">
          <Progress value={percent(downloading.done, downloading.total)} label={`Downloading ${spec.name}`} />
          <span className="w-56 shrink-0 text-right text-xs text-muted tabular-nums">
            {percent(downloading.done, downloading.total)}% · {downloading.bps > 0 ? rate(downloading.bps) : "starting"}
            {eta(downloading.done, downloading.total, downloading.bps) && ` · ${eta(downloading.done, downloading.total, downloading.bps)}`}
          </span>
        </div>
      )}
      {failed && <p className="mt-2 text-xs text-danger">Download failed: {failed.error}</p>}
    </div>
  );
}

