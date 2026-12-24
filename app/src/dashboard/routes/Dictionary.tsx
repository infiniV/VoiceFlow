import { useMemo, useState } from "react";
import type { FormEvent } from "react";
import { commands, events } from "@/lib/bindings";
import type { DictionaryEntry_Serialize, EntryKind, EntryStatus, Suggestion } from "@/lib/bindings";
import { errorMessage } from "@/lib/platform";
import { plural } from "@/lib/format";
import { Action, Button, Empty, Field, Input, Select, Switch, Tabs, useToast } from "@/dashboard/components/ui";
import { useEvent, useLoad } from "@/dashboard/hooks";

type Tab = "active" | "suggested" | "learned" | "rejected";

const isLearned = (e: DictionaryEntry_Serialize) => (e.source === "HistoryEdit" || e.source === "FixLast") && e.status === "Active";

const filters: Record<Exclude<Tab, "suggested">, (e: DictionaryEntry_Serialize) => boolean> = {
  active: (e) => e.status === "Active",
  learned: isLearned,
  rejected: (e) => e.status === "Rejected",
};

const empties: Record<Tab, { title: string; body: string }> = {
  active: { title: "No words yet.", body: "Add names and terms VoiceFlow gets wrong. It also asks when you fix a dictation." },
  suggested: { title: "Nothing to check.", body: "When you fix a word in a dictation, VoiceFlow asks here whether to always write it that way." },
  learned: { title: "Nothing learned yet.", body: "What you say yes to shows up here, and you can undo it." },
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
      toast.push(`Removed “${entry.term}”`);
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };

  const q = query.trim().toLowerCase();
  const asks = (suggested.data ?? []).filter((s) => !q || s.term.toLowerCase().includes(q) || s.heard.toLowerCase().includes(q));
  const visible = (tab === "suggested" ? [] : entries.filter(filters[tab]))
    .filter((e) => !q || e.term.toLowerCase().includes(q) || e.heard_as.some((h) => h.toLowerCase().includes(q)));

  const tabs = [
    { id: "active" as const, label: "Your words", count: entries.filter(filters.active).length },
    { id: "suggested" as const, label: "Is this right?", count: suggested.data?.length ?? 0 },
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
      {(error ?? suggested.error) && <p role="alert" className="alert mt-4">{error ?? suggested.error}</p>}
      {tab === "suggested" && asks.length > 0 ? (
        <ul className="rows -mt-px">
          {asks.map((s) => (
            <li key={s.id}>
              <p className="min-w-0 wrap-anywhere">
                Always write “{s.term}” for “{s.heard}”?
              </p>
              <div className="acts justify-end">
                <Button aria-label={`Yes, always write ${s.term} for ${s.heard}`} onClick={() => void answer(s, true)}>
                  Yes
                </Button>
                <Action aria-label={`No, keep ${s.heard}`} onClick={() => void answer(s, false)}>
                  No
                </Action>
              </div>
            </li>
          ))}
        </ul>
      ) : data && visible.length === 0 ? (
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
