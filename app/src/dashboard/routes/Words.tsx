import { useMemo, useRef, useState } from "react";
import type { FormEvent } from "react";
import { commands, events } from "@/lib/bindings";
import type { DictionaryEntry_Serialize, Suggestion } from "@/lib/bindings";
import { errorMessage } from "@/lib/platform";
import { Action, Button, Empty, Field, Input, Option, Switch, useToast } from "@/dashboard/components/ui";
import { useEvent, useFocusNext, useLoad } from "@/dashboard/hooks";
import { useSettings } from "@/dashboard/settings";

const FIND = '[aria-label="Find a word"]';
const FILE_NAMES = "File names from your project";
const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();
const quoted = (list: string[]) => list.map((h) => `“${h}”`).join(", ");

/** What a word does, in one line. A snippet from an older version writes its longer text when its own name is said. */
function about(e: DictionaryEntry_Serialize): string {
  const text = e.kind === "Snippet" ? e.expansion?.trim() : null;
  const heard = e.heard_as.filter((h) => !text || !same(h, e.term));
  return [
    text ? `say it to get “${text.replace(/\s*\n\s*/g, " / ")}”` : "",
    heard.length ? `${text ? "also " : ""}when it hears ${quoted(heard)}` : "",
    e.apps.length ? `only in ${e.apps.join(", ")}` : "",
  ]
    .filter(Boolean)
    .join(", ");
}

/** What VoiceFlow writes right from now on: first what it wants to know, then the words in use. */
export function WordsPage() {
  const toast = useToast();
  const { settings, save } = useSettings();
  const focusNext = useFocusNext();
  const { data, error, reload } = useLoad(() => commands.dictionaryList());
  const suggested = useLoad(() => commands.suggestionsList());
  const [query, setQuery] = useState("");
  const asks = suggested.data ?? [];
  const words = useMemo(() => (data ?? []).filter((e) => e.status === "Active").sort((a, b) => a.term.localeCompare(b.term)), [data]);

  const reloadAll = () => Promise.all([reload(), suggested.reload()]);
  // A yes can also come from the question after a correction, while this page is open.
  useEvent(events.learnedEvent, () => void reloadAll());

  const attempt = async (fn: () => Promise<unknown>) => {
    try {
      await fn();
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };

  const answer = (s: Suggestion, yes: boolean) =>
    attempt(async () => {
      const at = asks.findIndex((x) => x.id === s.id);
      const next = asks[at + 1] ?? asks[at - 1];
      await commands.suggestionAnswer(s.id, yes);
      await reloadAll();
      focusNext(next ? `[data-ask="${next.id}"]` : FIND);
      toast.push(yes ? `From now on “${s.heard}” becomes “${s.term}”.` : `“${s.heard}” stays as it is.`);
    });

  const remove = (e: DictionaryEntry_Serialize) =>
    attempt(async () => {
      const learned = e.source === "HistoryEdit" || e.source === "FixLast";
      // A learned word is refused, not forgotten, or the next correction would suggest it again.
      await (learned ? commands.dictionarySetStatus(e.id, "Rejected") : commands.dictionaryDelete(e.id));
      await reloadAll();
      focusNext(FIND);
      const undo = () => attempt(async () => {
        await (learned ? commands.dictionarySetStatus(e.id, "Active") : commands.dictionaryUpsert({ ...e, id: 0 }));
        await reload();
      });
      toast.push(`Removed “${e.term}”.`, { action: { label: "Undo", run: () => void undo() } });
    });

  const q = query.trim().toLowerCase();
  const found = words.filter((e) => [e.term, e.expansion ?? "", ...e.heard_as].some((w) => w.toLowerCase().includes(q)));
  const failed = error ?? suggested.error;

  return (
    <>
      <h1 className="sr-only">Words</h1>
      <AddWord words={words} onAdded={reloadAll} />
      {failed && <p role="alert" className="alert mt-4">{failed}</p>}
      {asks.length > 0 && (
        <section aria-labelledby="asks" className="mt-10">
          <h2 id="asks" className="mb-3">
            Is this right?
          </h2>
          <ul className="rows">
            {asks.map((s) => (
              <li key={s.id}>
                <div className="min-w-0">
                  <p className="wrap-anywhere">{s.term}</p>
                  <p className="small soft wrap-anywhere">You changed “{s.heard}” to this.</p>
                </div>
                <div className="acts justify-end">
                  <Button data-ask={s.id} aria-label={`Yes, use ${s.term}`} onClick={() => void answer(s, true)}>
                    Yes, use it
                  </Button>
                  <Action aria-label={`No, not ${s.term}`} onClick={() => void answer(s, false)}>
                    No
                  </Action>
                </div>
              </li>
            ))}
          </ul>
        </section>
      )}
      {words.length > 0 && (
        <section aria-labelledby="words">
          <div className="dayrow">
            <h2 id="words">Your words</h2>
            <Input type="search" aria-label="Find a word" placeholder="Find a word" value={query} onChange={(e) => setQuery(e.target.value)} className="find" />
          </div>
          {found.length === 0 && <p className="soft py-4">No word matches “{query.trim()}”.</p>}
          <ul className="rows -mt-px">
            {found.map((e) => (
              <li key={e.id}>
                <div className="min-w-0">
                  <p className="wrap-anywhere">{e.term}</p>
                  {about(e) && <p className="small soft wrap-anywhere">{about(e)}</p>}
                </div>
                <Action aria-label={`Remove ${e.term}`} onClick={() => void remove(e)}>
                  Remove
                </Action>
              </li>
            ))}
          </ul>
        </section>
      )}
      {data && suggested.data && words.length === 0 && asks.length === 0 && (
        <Empty title="No words yet.">Add names and terms VoiceFlow gets wrong. It also learns when you fix a dictation, and asks here before it uses anything.</Empty>
      )}
      {settings && (
        <div className="mt-10">
          <Option label={FILE_NAMES} help="Say “settings fields dot ts” to get settingsFields.ts, the name in your project. It works in a terminal on Hyprland or X11, inside a git project. VoiceFlow reads the names of your files, never what is in them.">
            <Switch label={FILE_NAMES} checked={settings.text.file_names} onChange={(file_names) => void save({ text: { file_names } })} />
          </Option>
        </div>
      )}
    </>
  );
}

function AddWord({ words, onAdded }: { words: DictionaryEntry_Serialize[]; onAdded: () => Promise<unknown> }) {
  const toast = useToast();
  const field = useRef<HTMLInputElement>(null);
  const [term, setTerm] = useState("");
  const [heard, setHeard] = useState("");

  const submit = async (ev: FormEvent) => {
    ev.preventDefault();
    const word = term.trim();
    field.current?.focus();
    if (!word) return;
    const typed = heard.split(",").map((h) => h.trim()).filter(Boolean);
    // Only a word in use is added to. One that waits for an answer lists spellings nobody has said yes to.
    const known = words.find((e) => same(e.term, word));
    const heard_as = [...(known?.heard_as ?? []), ...typed].filter((h, i, all) => all.findIndex((x) => same(x, h)) === i);
    try {
      await commands.dictionaryUpsert({
        id: 0,
        kind: "Replacement",
        expansion: null,
        apps: [],
        source: "Manual",
        status: "Active",
        stt_bias: true,
        case_sensitive: false,
        hits: 0,
        misses: 0,
        created_at: new Date().toISOString(),
        last_used_at: null,
        ...known,
        term: word,
        heard_as,
      });
      setTerm("");
      setHeard("");
      toast.push(`Added “${word}”.`);
      await onAdded();
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    }
  };

  return (
    <form onSubmit={(e) => void submit(e)} className="grid items-end gap-3 sm:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_auto]">
      <Field label="Write it like this">
        <Input ref={field} value={term} onChange={(e) => setTerm(e.target.value)} placeholder="Kubernetes" autoComplete="off" spellCheck={false} />
      </Field>
      <Field label="When I say (optional)">
        <Input value={heard} onChange={(e) => setHeard(e.target.value)} placeholder="Cooper Netties" autoComplete="off" spellCheck={false} />
      </Field>
      <Button type="submit" variant="main">
        Add
      </Button>
    </form>
  );
}
