import { useMemo, useState } from "react";
import type { FormEvent } from "react";
import { commands } from "@/lib/bindings";
import type { DictionaryEntry_Serialize, EntryKind, EntryStatus } from "@/lib/bindings";
import { errorMessage } from "@/lib/platform";
import { plural } from "@/lib/format";
import { Action, Button, Empty, Field, Input, Select, Switch, Tabs, useToast } from "@/dashboard/components/ui";
import { useLoad } from "@/dashboard/hooks";

type Tab = "active" | "candidates" | "learned" | "rejected";

const isLearned = (e: DictionaryEntry_Serialize) => (e.source === "HistoryEdit" || e.source === "FixLast") && e.status !== "Rejected";

const filters: Record<Tab, (e: DictionaryEntry_Serialize) => boolean> = {
  active: (e) => e.status === "Active",
  candidates: (e) => e.status === "Candidate",
  learned: isLearned,
  rejected: (e) => e.status === "Rejected",
};

const empties: Record<Tab, { title: string; body: string }> = {
  active: { title: "No words yet.", body: "Add names and terms VoiceFlow gets wrong. It also learns when you fix a dictation." },
  candidates: { title: "Nothing to check.", body: "A fix you made once waits here until you make it again, or say yes to it." },
  learned: { title: "Nothing learned yet.", body: "Fix a word in a dictation. What VoiceFlow learns from it shows up here, and you can undo it." },
  rejected: { title: "Nothing turned down.", body: "Words you say no to stay here, so they are not learned again." },
};

/** Where an entry came from and what it does, in one line. */
function about(e: DictionaryEntry_Serialize): string {
  const heard = e.heard_as.length ? `when it hears ${e.heard_as.map((h) => `“${h}”`).join(", ")}` : "";
  const written = e.expansion ? `writes “${e.expansion.replace(/\s*\n\s*/g, " / ")}”` : "";
  const from = { Manual: "", FixLast: "from a fix", HistoryEdit: "from a fix", Import: "imported" }[e.source];
  return [heard, written, e.apps.length ? `only in ${e.apps.join(", ")}` : "", from, e.hits ? `used ${plural(e.hits, "time")}` : ""].filter(Boolean).join(", ");
}

export function DictionaryPage() {
  const toast = useToast();
  const { data, error, setData } = useLoad(() => commands.dictionaryList());
  const [tab, setTab] = useState<Tab>("active");
  const [query, setQuery] = useState("");
  const entries = useMemo(() => data ?? [], [data]);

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
      toast.push(`Removed “${entry.term}”`);
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };

  const q = query.trim().toLowerCase();
  const visible = entries
    .filter(filters[tab])
    .filter((e) => !q || e.term.toLowerCase().includes(q) || e.heard_as.some((h) => h.toLowerCase().includes(q)));

  const tabs = [
    { id: "active" as const, label: "Your words", count: entries.filter(filters.active).length },
    { id: "candidates" as const, label: "Is this right?", count: entries.filter(filters.candidates).length },
    { id: "learned" as const, label: "Learned", count: entries.filter(filters.learned).length },
    { id: "rejected" as const, label: "Turned down", count: entries.filter(filters.rejected).length },
  ];

  return (
    <>
      <h1 className="sr-only">Words</h1>
      <AddEntry onAdded={(e) => setData((list) => [...(list ?? []), e])} />
      <div className="dayrow">
        <Tabs label="Lists of words" value={tab} onChange={setTab} tabs={tabs} />
        <Input type="search" aria-label="Find a word" placeholder="Find a word" value={query} onChange={(e) => setQuery(e.target.value)} className="find max-w-56 grow basis-40" />
      </div>
      {error && <p role="alert" className="alert mt-4">{error}</p>}
      {data && visible.length === 0 ? (
        <Empty title={q ? `No word matches “${query}”.` : empties[tab].title}>{!q && empties[tab].body}</Empty>
      ) : (
        <ul className="rows -mt-px">
          {visible.map((e) => (
            <li key={e.id}>
              <div className="min-w-0">
                <p className="wrap-anywhere">{e.term}</p>
                <p className="small soft wrap-anywhere">{about(e)}</p>
              </div>
              <div className="acts justify-end">
                {tab === "candidates" && (
                  <>
                    <Button onClick={() => setStatus(e, "Active", `Added “${e.term}”`)}>Yes, use it</Button>
                    <Action onClick={() => setStatus(e, "Rejected", `Won't use “${e.term}”`)}>No</Action>
                  </>
                )}
                {tab === "learned" && <Action onClick={() => setStatus(e, "Rejected", `Unlearned “${e.term}”`)}>Unlearn</Action>}
                {tab === "rejected" && <Action onClick={() => setStatus(e, "Active", `Restored “${e.term}”`)}>Restore</Action>}
                {tab === "active" && (
                  <>
                    <span className="small soft inline-flex items-center gap-2">
                      Listen for it
                      <Switch checked={e.stt_bias} onChange={(v) => toggleBias(e, v)} label={`Listen for ${e.term}`} />
                    </span>
                    <Action aria-label={`Remove ${e.term}`} onClick={() => remove(e)}>
                      Remove
                    </Action>
                  </>
                )}
              </div>
            </li>
          ))}
        </ul>
      )}
    </>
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
    <form onSubmit={submit} className="grid items-end gap-3 sm:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_auto_auto]">
      <Field label={kind === "Snippet" ? "When I say" : "Write it like this"}>
        <Input value={term} onChange={(e) => setTerm(e.target.value)} placeholder={kind === "Snippet" ? "my address" : "Kubernetes"} autoComplete="off" />
      </Field>
      {kind === "Snippet" ? (
        <Field label="Write this">
          <Input value={expansion} onChange={(e) => setExpansion(e.target.value)} placeholder="12 Harbour Street" autoComplete="off" />
        </Field>
      ) : (
        <Field label="When it hears, with commas">
          <Input value={heard} onChange={(e) => setHeard(e.target.value)} placeholder="cooper net ease" autoComplete="off" />
        </Field>
      )}
      <Field label="Kind">
        <Select value={kind} onChange={(e) => setKind(e.target.value as EntryKind)}>
          <option value="Replacement">Correction</option>
          <option value="Vocab">Word</option>
          <option value="Snippet">Longer text</option>
        </Select>
      </Field>
      <Button type="submit" variant="main" disabled={!term.trim()}>
        Add
      </Button>
    </form>
  );
}
