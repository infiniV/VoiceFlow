import { useEffect, useMemo, useState } from "react";
import { Link } from "react-router";
import { Check, Copy, Pencil, Search, Trash2 } from "lucide-react";
import { commands } from "@/lib/bindings";
import type { DictationRecord_Serialize } from "@/lib/bindings";
import { dayLabel, deliveryLabel, timeOfDay, words } from "@/lib/format";
import { copyText, errorMessage } from "@/lib/platform";
import { Badge, Button, Empty, IconButton, PageHeader, Panel, useToast } from "@/dashboard/components/ui";
import { LearnedToast } from "@/dashboard/components/LearnedToast";
import { useLoad } from "@/dashboard/hooks";

const PAGE = 50;

function Stat({ label, value, sub, accent }: { label: string; value: string; sub?: string; accent?: boolean }) {
  return (
    <div>
      <p className="eyebrow">{label}</p>
      <p className={`mt-2 font-display text-4xl font-medium tracking-tight tabular-nums ${accent ? "text-accent" : ""}`}>{value}</p>
      {sub && <p className="mt-1 font-mono text-xs text-muted">{sub}</p>}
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
  const today = new Date().toLocaleDateString([], { weekday: "long", month: "long", day: "numeric", year: "numeric" }).replace(/,/g, " ·");

  return (
    <>
      <PageHeader eyebrow={today} title="Home" lead="Everything you dictated, on this machine only. Fix a line and VoiceFlow learns the spelling." />

      <div className="grid grid-cols-2 gap-8 border-b border-line pb-10 md:grid-cols-4">
        <Stat label="Words" value={s ? s.words.toLocaleString() : "–"} sub={s ? `+${s.words_today.toLocaleString()} today` : undefined} />
        <Stat label="Dictations" value={s ? s.dictations.toLocaleString() : "–"} />
        <Stat label="Audio" value={s ? `${Math.round(s.audio_ms / 60000)}m` : "–"} sub="spoken" />
        <Stat label="Release → paste" value={s?.release_to_paste_p50_ms != null ? `${s.release_to_paste_p50_ms}ms` : "–"} sub="median, last 100" accent />
      </div>

      <Panel className="mt-10 grid gap-6 p-6 md:grid-cols-[1.2fr_2fr]">
        <div>
          <p className="eyebrow">Edits per 100 words</p>
          <p className="mt-2 font-display text-6xl font-medium tracking-tight tabular-nums">{m?.edits_per_100_words != null ? m.edits_per_100_words.toFixed(1) : "–"}</p>
          <p className="mt-2 text-sm text-muted">{m ? `Over your last ${m.window} dictations. Lower is better.` : "Learning metrics load here."}</p>
        </div>
        <dl className="grid grid-cols-2 gap-x-6 gap-y-4 self-center">
          <div>
            <dt className="eyebrow">No edits needed</dt>
            <dd className="mt-1 font-mono text-lg">{pct(m?.zero_edit_rate ?? null)}</dd>
          </div>
          <div>
            <dt className="eyebrow">Repeat errors</dt>
            <dd className="mt-1 font-mono text-lg">{pct(m?.repeat_error_rate ?? null)}</dd>
          </div>
          <div>
            <dt className="eyebrow">Active rules</dt>
            <dd className="mt-1 font-mono text-lg">{m?.active_rules ?? "–"}</dd>
          </div>
          <div>
            <dt className="eyebrow">Waiting to learn</dt>
            <dd className="mt-1 font-mono text-lg">
              {m ? (
                <Link to="/dictionary" className="text-accent hover:underline">
                  {m.candidates} candidates
                </Link>
              ) : (
                "–"
              )}
            </dd>
          </div>
        </dl>
      </Panel>

      <div className="mt-12 mb-6 flex items-center gap-3">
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
        {history.data && <span className="font-mono text-xs text-muted">{history.data.total} total</span>}
      </div>

      {history.error && <p className="text-sm text-danger">{history.error}</p>}
      {history.data && history.data.items.length === 0 && (
        <Empty title={query ? "Nothing matches" : "No dictations yet"}>
          {query ? "Try a different word." : "Hold your hotkey anywhere, speak, and release. The text lands at your cursor and shows up here."}
        </Empty>
      )}

      <div className="space-y-8">
        {groups.map((g) => (
          <section key={g.day}>
            <p className="eyebrow mb-2 border-b border-line pb-2">
              {g.day} · {g.items.length} {g.items.length === 1 ? "entry" : "entries"}
            </p>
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
}: {
  rec: DictationRecord_Serialize;
  editing: boolean;
  onEdit: () => void;
  onCancel: () => void;
  onSave: (fin: string) => void;
  onDelete: () => void;
  onCopy: () => void;
}) {
  const text = rec.fin ?? rec.pasted;
  const [draft, setDraft] = useState(text);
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
        <div className="mt-1.5 flex flex-wrap items-center gap-2 font-mono text-[11px] tracking-wide text-muted uppercase">
          <span>{words(text)} words</span>
          {rec.app && <span>· {rec.app}</span>}
          <span>· {deliveryLabel(rec.delivery)}</span>
          {rec.fin != null && <Badge>edited</Badge>}
        </div>
      </div>
      {!editing && (
        <div className="flex items-start gap-0.5 opacity-60 transition-opacity group-hover:opacity-100 focus-within:opacity-100">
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
