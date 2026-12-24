import { useMemo, useState } from "react";
import type { FormEvent } from "react";
import { Plus, Search, Trash2, Undo2 } from "lucide-react";
import { commands, events } from "@/lib/bindings";
import type { DictionaryEntry_Serialize, EntryKind, EntryStatus, Suggestion } from "@/lib/bindings";
import { errorMessage } from "@/lib/platform";
import { plural } from "@/lib/format";
import { Badge, Button, Empty, IconButton, Input, PageHeader, Panel, Select, Switch, Tabs, useToast } from "@/dashboard/components/ui";
import { useEvent, useLoad } from "@/dashboard/hooks";

type Tab = "active" | "suggested" | "learned" | "rejected";

const isLearned = (e: DictionaryEntry_Serialize) => (e.source === "HistoryEdit" || e.source === "FixLast") && e.status === "Active";

const filters: Record<Exclude<Tab, "suggested">, (e: DictionaryEntry_Serialize) => boolean> = {
  active: (e) => e.status === "Active",
  learned: isLearned,
  rejected: (e) => e.status === "Rejected",
};

const empties: Record<Tab, { title: string; body: string }> = {
  active: { title: "No active entries", body: "Add a word below, or fix a dictation on Home and VoiceFlow will learn it." },
  suggested: { title: "No suggestions", body: "Fix a word in a dictation and VoiceFlow asks here whether to always write it that way." },
  learned: { title: "Nothing learned yet", body: "Suggestions you say yes to show up here, and you can undo them." },
  rejected: { title: "Nothing rejected", body: "Entries you reject or undo land here so they are not learned again." },
};

export function DictionaryPage() {
  const toast = useToast();
  const { data, error, setData, reload } = useLoad(() => commands.dictionaryList());
  const suggested = useLoad(() => commands.suggestionsList());
  const [tab, setTab] = useState<Tab>("active");
  const [query, setQuery] = useState("");
  const entries = useMemo(() => data ?? [], [data]);

  const reloadAll = () => {
    void reload();
    void suggested.reload();
  };
  // A yes can also come from the toast after a correction, while this page is open.
  useEvent(events.learnedEvent, reloadAll);

  const answer = async (s: Suggestion, yes: boolean) => {
    try {
      await commands.suggestionAnswer(s.id, yes);
      reloadAll();
      toast.push(yes ? `From now on “${s.heard}” becomes “${s.term}”.` : `“${s.heard}” stays as it is.`);
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };

  const replace = (next: DictionaryEntry_Serialize) => setData((list) => (list ?? []).map((e) => (e.id === next.id ? next : e)));

  const setStatus = async (entry: DictionaryEntry_Serialize, status: EntryStatus, message: string) => {
    try {
      await commands.dictionarySetStatus(entry.id, status);
      replace({ ...entry, status });
      toast.push(message, {
        action: { label: "Undo", run: () => void commands.dictionarySetStatus(entry.id, entry.status).then(() => replace(entry)) },
      });
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };

  const toggleBias = async (entry: DictionaryEntry_Serialize, stt_bias: boolean) => {
    try {
      replace(await commands.dictionaryUpsert({ ...entry, stt_bias }));
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };

  const remove = async (entry: DictionaryEntry_Serialize) => {
    try {
      await commands.dictionaryDelete(entry.id);
      setData((list) => (list ?? []).filter((e) => e.id !== entry.id));
      toast.push(`Deleted “${entry.term}”`);
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };

  const q = query.trim().toLowerCase();
  const asks = (suggested.data ?? []).filter((s) => !q || s.term.toLowerCase().includes(q) || s.heard.toLowerCase().includes(q));
  const visible = (tab === "suggested" ? [] : entries.filter(filters[tab]))
    .filter((e) => !q || e.term.toLowerCase().includes(q) || e.heard_as.some((h) => h.toLowerCase().includes(q)));

  const tabs = [
    { id: "active" as const, label: "Active", count: entries.filter(filters.active).length },
    { id: "suggested" as const, label: "Suggested", count: suggested.data?.length ?? 0 },
    { id: "learned" as const, label: "Learned", count: entries.filter(filters.learned).length },
    { id: "rejected" as const, label: "Rejected", count: entries.filter(filters.rejected).length },
  ];

  return (
    <div className="enter">
      <PageHeader
        title="Dictionary"
        lead="Words VoiceFlow should hear right, phrases it should swap, and snippets it expands. Fixes you make on Home are learned here."
      />
      <AddEntry onAdded={(e) => setData((list) => [...(list ?? []), e])} />
      <div className="mt-8 mb-4 flex flex-wrap items-center justify-between gap-3">
        <Tabs value={tab} onChange={setTab} tabs={tabs} />
        <label className="relative">
          <Search size={14} className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-muted" />
          <Input aria-label="Search dictionary" placeholder="Search terms" value={query} onChange={(e) => setQuery(e.target.value)} className="w-60 pl-8" />
        </label>
      </div>
      {(error ?? suggested.error) && <p className="mb-4 text-sm text-danger">{error ?? suggested.error}</p>}
      {tab === "suggested" && asks.length > 0 ? (
        <Panel className="divide-y divide-line">
          {asks.map((s) => (
            <div key={s.id} className="flex flex-wrap items-center gap-4 px-5 py-4">
              <p className="min-w-0 flex-1">
                Always write <span className="font-medium">“{s.term}”</span> for “{s.heard}”?
              </p>
              <Button size="sm" aria-label={`Yes, always write ${s.term} for ${s.heard}`} onClick={() => void answer(s, true)}>
                Yes
              </Button>
              <Button size="sm" variant="ghost" aria-label={`No, keep ${s.heard}`} onClick={() => void answer(s, false)}>
                No
              </Button>
            </div>
          ))}
        </Panel>
      ) : data && visible.length === 0 ? (
        <Empty title={q ? "No matches" : empties[tab].title}>{q ? `Nothing matches “${query}”.` : empties[tab].body}</Empty>
      ) : (
        <Panel className="divide-y divide-line">
          {visible.map((e) => (
            <div key={e.id} className="flex flex-wrap items-center gap-4 px-5 py-4">
              <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="font-medium">{e.term}</span>
                  <Badge tone="muted">{e.kind.toLowerCase()}</Badge>
                  {e.source !== "Manual" && <Badge tone="muted">{e.source === "FixLast" ? "fix last" : e.source === "HistoryEdit" ? "from edit" : "import"}</Badge>}
                </div>
                <div className="mt-1.5 flex flex-wrap items-center gap-1.5 text-xs text-muted">
                  {e.heard_as.length > 0 && <span>heard as</span>}
                  {e.heard_as.map((h) => (
                    <span key={h} className="rounded border border-line bg-secondary px-1.5 py-0.5 font-mono">
                      {h}
                    </span>
                  ))}
                  {e.expansion && <span className="truncate font-mono">→ {e.expansion.replace(/\n/g, " ⏎ ")}</span>}
                  {e.apps.length > 0 && <span>only in {e.apps.join(", ")}</span>}
                </div>
              </div>
              <span className="w-16 text-right text-xs text-muted tabular-nums">{plural(e.hits, "hit")}</span>
              <div className="flex items-center gap-2">
                {tab === "learned" && (
                  <Button size="sm" variant="outline" onClick={() => setStatus(e, "Rejected", `Unlearned “${e.term}”`)}>
                    <Undo2 size={13} />
                    Undo
                  </Button>
                )}
                {tab === "rejected" && (
                  <Button size="sm" variant="outline" onClick={() => setStatus(e, "Active", `Restored “${e.term}”`)}>
                    Restore
                  </Button>
                )}
                {tab === "active" && (
                  <>
                    <span className="flex items-center gap-2 text-xs text-muted">
                      bias
                      <Switch checked={e.stt_bias} onChange={(v) => toggleBias(e, v)} label={`Bias speech model toward ${e.term}`} />
                    </span>
                    <IconButton label={`Delete ${e.term}`} onClick={() => remove(e)}>
                      <Trash2 size={15} />
                    </IconButton>
                  </>
                )}
              </div>
            </div>
          ))}
        </Panel>
      )}
    </div>
  );
}

function AddEntry({ onAdded }: { onAdded: (e: DictionaryEntry_Serialize) => void }) {
  const toast = useToast();
  const [term, setTerm] = useState("");
  const [heard, setHeard] = useState("");
  const [kind, setKind] = useState<EntryKind>("Replacement");
  const [expansion, setExpansion] = useState("");

  const submit = async (ev: FormEvent) => {
    ev.preventDefault();
    if (!term.trim()) return;
    try {
      const saved = await commands.dictionaryUpsert({
        id: 0,
        term: term.trim(),
        heard_as: heard
          .split(",")
          .map((h) => h.trim())
          .filter(Boolean),
        kind,
        expansion: kind === "Snippet" ? expansion : null,
        apps: [],
        source: "Manual",
        status: "Active",
        stt_bias: kind !== "Snippet",
        case_sensitive: false,
        hits: 0,
        misses: 0,
        created_at: new Date().toISOString(),
        last_used_at: null,
      });
      onAdded(saved);
      toast.push(`Added “${saved.term}”`);
      setTerm("");
      setHeard("");
      setExpansion("");
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };

  return (
    <Panel className="p-5">
      <h2 className="mb-3 text-sm font-medium">Add entry</h2>
      <form onSubmit={submit} className="flex flex-wrap items-end gap-3">
        <label className="flex flex-col gap-1.5 text-xs text-muted">
          {kind === "Snippet" ? "Trigger" : "Term"}
          <Input value={term} onChange={(e) => setTerm(e.target.value)} placeholder={kind === "Snippet" ? "sig" : "Kubernetes"} className="w-48" />
        </label>
        {kind === "Snippet" ? (
          <label className="flex min-w-0 flex-1 flex-col gap-1.5 text-xs text-muted">
            Expands to
            <Input value={expansion} onChange={(e) => setExpansion(e.target.value)} placeholder="Best regards, …" />
          </label>
        ) : (
          <label className="flex min-w-0 flex-1 flex-col gap-1.5 text-xs text-muted">
            Heard as (comma separated)
            <Input value={heard} onChange={(e) => setHeard(e.target.value)} placeholder="cooper net ease, cuber netties" />
          </label>
        )}
        <label className="flex flex-col gap-1.5 text-xs text-muted">
          Kind
          <Select aria-label="Kind" value={kind} onChange={(e) => setKind(e.target.value as EntryKind)}>
            <option value="Vocab">Vocab</option>
            <option value="Replacement">Replacement</option>
            <option value="Snippet">Snippet</option>
          </Select>
        </label>
        <Button type="submit" variant="primary" disabled={!term.trim()}>
          <Plus size={15} />
          Add
        </Button>
      </form>
    </Panel>
  );
}
