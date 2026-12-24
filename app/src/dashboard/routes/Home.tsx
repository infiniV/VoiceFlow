import { useEffect, useMemo, useState } from "react";
import { Link } from "react-router";
import { Check, Copy, Pencil, Play, RefreshCw, Search, Star, Trash2 } from "lucide-react";
import { commands } from "@/lib/bindings";
import type { DictationRecord_Serialize, ModelRow_Serialize } from "@/lib/bindings";
import { dayLabel, deliveryLabel, timeOfDay, words } from "@/lib/format";
import { copyText, errorMessage, fileSrc } from "@/lib/platform";
import { Badge, Button, Empty, IconButton, PageHeader, Select, useToast } from "@/dashboard/components/ui";
import { LearnedToast } from "@/dashboard/components/LearnedToast";
import { useLoad } from "@/dashboard/hooks";

const PAGE = 50;

type DiffPart = { text: string; kind: "same" | "add" | "del" };

/** Word-level diff (LCS) from `a` to `b`. */
export function wordDiff(a: string, b: string): DiffPart[] {
  const x = a.split(/\s+/).filter(Boolean);
  const y = b.split(/\s+/).filter(Boolean);
  const lcs = Array.from({ length: x.length + 1 }, () => new Array<number>(y.length + 1).fill(0));
  for (let i = x.length - 1; i >= 0; i--) for (let j = y.length - 1; j >= 0; j--) lcs[i][j] = x[i] === y[j] ? lcs[i + 1][j + 1] + 1 : Math.max(lcs[i + 1][j], lcs[i][j + 1]);
  const out: DiffPart[] = [];
  const push = (text: string, kind: DiffPart["kind"]) => {
    const last = out[out.length - 1];
    if (last && last.kind === kind) last.text += ` ${text}`;
    else out.push({ text, kind });
  };
  let i = 0;
  let j = 0;
  while (i < x.length || j < y.length) {
    if (i < x.length && j < y.length && x[i] === y[j]) {
      push(x[i], "same");
      i++;
      j++;
    } else if (j < y.length && (i >= x.length || lcs[i][j + 1] >= lcs[i + 1][j])) push(y[j++], "add");
    else push(x[i++], "del");
  }
  return out;
}

function Diff({ before, after }: { before: string; after: string }) {
  return (
    <p data-testid="retranscribe-diff" className="text-[15px] leading-relaxed">
      {wordDiff(before, after).map((p, k) => (
        <span key={k}>
          {k > 0 && " "}
          {p.kind === "same" ? p.text : p.kind === "add" ? <ins className="rounded bg-accent/15 text-accent-ink no-underline">{p.text}</ins> : <del className="text-muted">{p.text}</del>}
        </span>
      ))}
    </p>
  );
}

function Stat({ label, value, sub }: { label: string; value: string; sub?: string }) {
  return (
    <div>
      <dt className="eyebrow">{label}</dt>
      <dd className="mt-1 text-xl font-medium tabular-nums">{value}</dd>
      {sub && <dd className="text-xs text-muted">{sub}</dd>}
    </div>
  );
}

function pct(v: number | null): string {
  return v == null ? "–" : `${Math.round(v * 100)}%`;
}

export function HomePage() {
  const toast = useToast();
  const stats = useLoad(() => commands.stats());
  const metrics = useLoad(() => commands.learningMetrics());
  const [search, setSearch] = useState("");
  const [query, setQuery] = useState("");
  const [limit, setLimit] = useState(PAGE);
  const history = useLoad(() => commands.historyList({ search: query || null, offset: 0, limit }), `${limit}:${query}`);
  const [editing, setEditing] = useState<number | null>(null);

  useEffect(() => {
    const t = setTimeout(() => setQuery(search.trim()), 200);
    return () => clearTimeout(t);
  }, [search]);

  const groups = useMemo(() => {
    const out: { day: string; items: DictationRecord_Serialize[] }[] = [];
    for (const item of history.data?.items ?? []) {
      const day = dayLabel(item.created_at);
      const last = out[out.length - 1];
      if (last && last.day === day) last.items.push(item);
      else out.push({ day, items: [item] });
    }
    return out;
  }, [history.data]);

  const saveEdit = async (rec: DictationRecord_Serialize, fin: string) => {
    if (rec.id == null) return;
    try {
      const learned = await commands.historyEdit(rec.id, fin);
      history.setData((page) => page && { ...page, items: page.items.map((h) => (h.id === rec.id ? { ...h, fin } : h)) });
      setEditing(null);
      void metrics.reload();
      if (learned.length) {
        toast.push(<LearnedToast entries={learned} />, {
          ms: 9000,
          action: {
            label: "Undo",
            run: () => {
              void Promise.all(learned.map((e) => commands.dictionarySetStatus(e.id, "Rejected"))).then(
                () => {
                  toast.push("Forgot it. VoiceFlow won't learn that again.");
                  void metrics.reload();
                },
                (e) => toast.push(errorMessage(e), { tone: "error" }),
              );
            },
          },
        });
      } else {
        toast.push("Saved. Nothing new to learn from that edit.");
      }
    } catch (e) {
      toast.push(`Could not save: ${errorMessage(e)}`, { tone: "error" });
    }
  };

  const setSaved = async (rec: DictationRecord_Serialize, saved: boolean) => {
    if (rec.id == null) return;
    const flip = (v: boolean) => history.setData((page) => page && { ...page, items: page.items.map((h) => (h.id === rec.id ? { ...h, saved: v } : h)) });
    flip(saved);
    try {
      await commands.historySetSaved(rec.id, saved);
    } catch (e) {
      flip(!saved);
      toast.push(errorMessage(e), { tone: "error" });
    }
  };

  const remove = async (rec: DictationRecord_Serialize) => {
    if (rec.id == null) return;
    try {
      await commands.historyDelete(rec.id);
      history.setData((page) => page && { items: page.items.filter((h) => h.id !== rec.id), total: page.total - 1 });
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };

  const s = stats.data;
  const m = metrics.data;

  return (
    <>
      <PageHeader title="Home" lead="Everything you dictated, on this machine only. Click a line to correct it and VoiceFlow learns the spelling." />

      <section aria-label="Your numbers" className="grid gap-x-10 gap-y-6 border-y border-line py-6 md:grid-cols-[3fr_2fr]">
        <dl className="grid grid-cols-2 gap-6 sm:grid-cols-4">
          <Stat label="Words" value={s ? s.words.toLocaleString() : "–"} sub={s ? `${s.words_today.toLocaleString()} today` : undefined} />
          <Stat label="Dictations" value={s ? s.dictations.toLocaleString() : "–"} />
          <Stat label="Audio" value={s ? (s.audio_ms < 60000 ? `${Math.round(s.audio_ms / 1000)} s` : `${Math.round(s.audio_ms / 60000)} min`) : "–"} />
          <Stat label="Release to paste" value={s?.release_to_paste_p50_ms != null ? `${s.release_to_paste_p50_ms} ms` : "–"} sub="median, last 100" />
        </dl>
        <div className="md:border-l md:border-line md:pl-10">
          <div className="flex items-baseline gap-3">
            <p className="text-xl font-medium tabular-nums">{m?.edits_per_100_words != null ? m.edits_per_100_words.toFixed(1) : "–"}</p>
            <p className="eyebrow">Edits per 100 words</p>
          </div>
          <p className="mt-1 text-xs text-muted">
            {m
              ? `Last ${m.window} dictations, lower is better. ${pct(m.zero_edit_rate)} needed no edit, ${pct(m.repeat_error_rate)} repeated an old mistake, ${m.active_rules} rules active.`
              : "Learning numbers load here."}
          </p>
          {m && m.candidates > 0 && (
            <Link to="/dictionary" className="mt-2 inline-block text-sm text-accent-ink hover:underline">
              Review {m.candidates} {m.candidates === 1 ? "word" : "words"} waiting to be learned
            </Link>
          )}
        </div>
      </section>

      <div className="mt-10 mb-6 flex items-center gap-3">
        <label className="relative w-full max-w-md">
          <Search size={16} className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-muted" />
          <input
            type="search"
            aria-label="Search dictations"
            placeholder="Search dictations"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            className="h-10 w-full rounded-lg border border-line bg-surface pr-3 pl-9 text-sm outline-none focus:border-accent"
          />
        </label>
        {history.data && <span className="text-xs text-muted">{history.data.total} total</span>}
      </div>

      {history.error && <p role="alert" className="text-sm text-danger">Could not load your history: {history.error}</p>}
      {!history.data && !history.error && <p className="text-sm text-muted">Loading your dictations…</p>}
      {history.data && history.data.items.length === 0 && (
        <Empty title={query ? "Nothing matches" : "No dictations yet"}>
          {query ? "Try a different word." : "Hold your hotkey anywhere, speak, and release. The text lands at your cursor and shows up here."}
        </Empty>
      )}

      <div className="space-y-8">
        {groups.map((g) => (
          <section key={g.day}>
            <h2 className="mb-1 border-b border-line pb-2 text-sm font-medium">
              {g.day} <span className="font-normal text-muted">· {g.items.length} {g.items.length === 1 ? "entry" : "entries"}</span>
            </h2>
            <ul className="divide-y divide-line">
              {g.items.map((rec) => (
                <HistoryRow
                  key={rec.id ?? rec.created_at}
                  rec={rec}
                  editing={editing === rec.id}
                  onEdit={() => setEditing(rec.id)}
                  onCancel={() => setEditing(null)}
                  onSave={(fin) => saveEdit(rec, fin)}
                  onDelete={() => remove(rec)}
                  onStar={() => setSaved(rec, !rec.saved)}
                  onCopy={() => copyText(rec.fin ?? rec.pasted).then(() => toast.push("Copied"))}
                />
              ))}
            </ul>
          </section>
        ))}
      </div>

      {history.data && history.data.total > history.data.items.length && (
        <div className="mt-6 flex justify-center">
          <Button onClick={() => setLimit((l) => l + PAGE)}>Load more</Button>
        </div>
      )}
    </>
  );
}

function HistoryRow({
  rec,
  editing,
  onEdit,
  onCancel,
  onSave,
  onDelete,
  onCopy,
  onStar,
}: {
  rec: DictationRecord_Serialize;
  editing: boolean;
  onEdit: () => void;
  onCancel: () => void;
  onSave: (fin: string) => void;
  onDelete: () => void;
  onCopy: () => void;
  onStar: () => void;
}) {
  const toast = useToast();
  const text = rec.fin ?? rec.pasted;
  const [draft, setDraft] = useState(text);
  const [audio, setAudio] = useState<string | null>(null);
  const [redo, setRedo] = useState<{ models: ModelRow_Serialize[]; model: string; busy: boolean; result: string | null } | null>(null);
  const play = async () => {
    if (rec.id == null) return;
    try {
      const path = await commands.historyAudio(rec.id);
      if (path) setAudio(fileSrc(path));
      else toast.push("No audio was kept for this dictation. Turn on “Keep dictation audio” in Settings.");
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };
  const openRedo = async () => {
    try {
      const models = (await commands.listModels()).filter((m) => m.status === "Ready" && m.spec.family !== "Vad" && m.spec.family !== "Diarization");
      setRedo({ models, model: models.some((m) => m.spec.id === rec.stt_model) ? rec.stt_model : (models[0]?.spec.id ?? ""), busy: false, result: null });
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };
  const runRedo = async () => {
    if (rec.id == null || !redo) return;
    setRedo({ ...redo, busy: true, result: null });
    try {
      const result = await commands.historyRetranscribe(rec.id, redo.model || null);
      setRedo((r) => r && { ...r, busy: false, result });
    } catch (e) {
      setRedo((r) => r && { ...r, busy: false });
      toast.push(errorMessage(e), { tone: "error" });
    }
  };
  const startEdit = () => {
    setDraft(text);
    onEdit();
  };
  const changed = draft.trim() !== text && draft.trim().length > 0;
  return (
    <li className="group grid grid-cols-[3.5rem_1fr_auto] gap-4 py-4">
      <span className="pt-0.5 font-mono text-xs text-muted">{timeOfDay(rec.created_at)}</span>
      <div className="min-w-0">
        {editing ? (
          <div className="space-y-2">
            <textarea
              autoFocus
              aria-label="Edit dictation"
              value={draft}
              rows={Math.min(6, Math.max(2, Math.ceil(draft.length / 80)))}
              onChange={(e) => setDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") onCancel();
                if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && changed) onSave(draft.trim());
              }}
              className="w-full resize-y rounded-md border border-accent/60 bg-surface px-3 py-2 text-[15px] leading-relaxed outline-none"
            />
            <div className="flex items-center gap-2">
              <Button size="sm" variant="primary" disabled={!changed} onClick={() => onSave(draft.trim())}>
                <Check size={14} /> Save and learn
              </Button>
              <Button size="sm" variant="ghost" onClick={onCancel}>
                Cancel
              </Button>
              <span className="font-mono text-[11px] text-muted">Ctrl+Enter saves · Esc cancels</span>
            </div>
          </div>
        ) : (
          <button type="button" onClick={startEdit} className="w-full cursor-text text-left text-[15px] leading-relaxed text-fg" title="Click to correct">
            {text}
          </button>
        )}
        <div className="mt-1 flex flex-wrap items-center gap-x-1.5 text-xs text-muted">
          <span>{words(text)} words</span>
          {rec.app && <span>· {rec.app}</span>}
          <span>· {deliveryLabel(rec.delivery)}</span>
          {rec.fin != null && <Badge>edited</Badge>}
        </div>
        {audio !== null && <audio className="mt-2 h-8 w-full max-w-md" controls autoPlay src={audio} aria-label="Dictation audio" />}
        {redo && (
          <div className="mt-3 space-y-2 rounded-md border border-line p-3">
            <div className="flex flex-wrap items-center gap-2">
              <Select aria-label="Re-transcribe model" value={redo.model} onChange={(e) => setRedo({ ...redo, model: e.target.value, result: null })} className="max-w-64">
                {redo.models.length === 0 && <option value="">No downloaded models</option>}
                {redo.models.map((m) => (
                  <option key={m.spec.id} value={m.spec.id}>
                    {m.spec.name}
                  </option>
                ))}
              </Select>
              <Button size="sm" disabled={redo.busy || !redo.model} onClick={() => void runRedo()}>
                {redo.busy ? "Transcribing…" : "Transcribe"}
              </Button>
              <Button size="sm" variant="ghost" onClick={() => setRedo(null)}>
                Close
              </Button>
            </div>
            {redo.result != null &&
              (redo.result.trim() === text ? (
                <p className="text-sm text-muted">Same text as before.</p>
              ) : (
                <>
                  <Diff before={text} after={redo.result} />
                  <Button
                    size="sm"
                    variant="primary"
                    disabled={!redo.result.trim()}
                    onClick={() => {
                      onSave(redo.result!.trim());
                      setRedo(null);
                    }}
                  >
                    <Check size={14} /> Use this
                  </Button>
                </>
              ))}
          </div>
        )}
      </div>
      {!editing && (
        <div className="flex items-start gap-0.5 opacity-60 transition-opacity group-hover:opacity-100 focus-within:opacity-100">
          <IconButton label={rec.saved ? "Unstar" : "Star"} aria-pressed={rec.saved} onClick={onStar} className={rec.saved ? "text-accent-ink" : ""}>
            <Star size={15} fill={rec.saved ? "currentColor" : "none"} />
          </IconButton>
          <IconButton label="Play audio" onClick={() => void play()}>
            <Play size={15} />
          </IconButton>
          <IconButton label="Re-transcribe" onClick={() => void openRedo()}>
            <RefreshCw size={15} />
          </IconButton>
          <IconButton label="Copy" onClick={onCopy}>
            <Copy size={15} />
          </IconButton>
          <IconButton label="Edit" onClick={startEdit}>
            <Pencil size={15} />
          </IconButton>
          <IconButton label="Delete" onClick={onDelete}>
            <Trash2 size={15} />
          </IconButton>
        </div>
      )}
    </li>
  );
}
