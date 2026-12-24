import { useEffect, useMemo, useState } from "react";
import { Link, useLocation, useNavigate } from "react-router";
import { commands, events } from "@/lib/bindings";
import type { DictationRecord_Serialize, ModelRow_Serialize } from "@/lib/bindings";
import { clock, dayLabel, plural, timeOfDay, words } from "@/lib/format";
import { copyText, errorMessage, fileSrc } from "@/lib/platform";
import { Action, Button, Empty, Input, Keys, Select, TextArea, useToast } from "@/dashboard/components/ui";
import { LearnedToast } from "@/dashboard/components/LearnedToast";
import { Light } from "@/dashboard/components/Light";
import { useEvent, useLoad } from "@/dashboard/hooks";
import { useSettings } from "@/dashboard/settings";
import { FixLast } from "@/dashboard/routes/FixLast";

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
    <p data-testid="retranscribe-diff" className="read">
      {wordDiff(before, after).map((p, k) => (
        <span key={k}>
          {k > 0 && " "}
          {p.kind === "same" ? p.text : p.kind === "add" ? <ins>{p.text}</ins> : <del>{p.text}</del>}
        </span>
      ))}
    </p>
  );
}

function Stat({ label, value, sub }: { label: string; value: string; sub?: string }) {
  return (
    <div>
      <dt className="small soft">{label}</dt>
      <dd>{value}</dd>
      {sub && <dd className="small soft">{sub}</dd>}
    </div>
  );
}

function pct(v: number | null): string {
  return v == null ? "–" : `${Math.round(v * 100)}%`;
}

export function HomePage() {
  const toast = useToast();
  const navigate = useNavigate();
  const location = useLocation();
  const { settings } = useSettings();
  const fixing = new URLSearchParams(location.search).has("fix");
  const stats = useLoad(() => commands.stats());
  const metrics = useLoad(() => commands.learningMetrics());
  const [search, setSearch] = useState("");
  const [query, setQuery] = useState("");
  const [limit, setLimit] = useState(PAGE);
  const history = useLoad(() => commands.historyList({ search: query || null, offset: 0, limit }), `${limit}:${query}`);
  const [editing, setEditing] = useState<number | null>(null);
  // The row is written just before the app goes idle, so this is when a new dictation can be read.
  useEvent(events.phaseEvent, (p) => {
    if (p !== "Idle") return;
    void history.reload();
    void stats.reload();
  });

  useEffect(() => {
    const t = setTimeout(() => setQuery(search.trim()), 200);
    return () => clearTimeout(t);
  }, [search]);

  const latest = query ? undefined : history.data?.items[0];
  const groups = useMemo(() => {
    const out: { day: string; items: DictationRecord_Serialize[] }[] = [];
    for (const item of (history.data?.items ?? []).slice(query ? 0 : 1)) {
      const day = dayLabel(item.created_at);
      const last = out[out.length - 1];
      if (last && last.day === day) last.items.push(item);
      else out.push({ day, items: [item] });
    }
    return out;
  }, [history.data, query]);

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
  const entry = (rec: DictationRecord_Serialize, lead = false) => (
    <Dictation
      key={rec.id ?? rec.created_at}
      rec={rec}
      lead={lead}
      editing={editing === rec.id}
      onEdit={() => setEditing(rec.id)}
      onCancel={() => setEditing(null)}
      onSave={(fin) => saveEdit(rec, fin)}
      onDelete={() => remove(rec)}
      onStar={() => setSaved(rec, !rec.saved)}
      onCopy={() =>
        copyText(rec.fin ?? rec.pasted).then(
          () => toast.push("Copied"),
          (e) => toast.push(errorMessage(e), { tone: "error" }),
        )
      }
    />
  );
  const heading = query ? "Found" : groups[0]?.day === "Today" ? "Earlier today" : groups[0]?.day;

  return (
    <>
      <Light scene="dictation" className="light under-header" />
      <h1 className="sr-only">Dictation</h1>

      {fixing ? (
        <FixLast
          key={location.key}
          onClose={() => navigate("/", { replace: true })}
          onSaved={() => {
            void history.reload();
            void metrics.reload();
          }}
        />
      ) : (
        latest && entry(latest, true)
      )}

      {history.error && <p role="alert" className="alert">Your dictations couldn't be opened: {history.error}</p>}
      {!history.data && !history.error && <p role="status" className="soft">Opening your dictations…</p>}
      {history.data?.total === 0 && !query && !fixing && (
        <Empty title="Nothing here yet.">
          <p>
            Click into any text box, or your agent's prompt. Hold <Keys chord={settings?.hotkeys.hold} />, talk, and let go. The words go in there, and a copy is kept here.
          </p>
          <p className="small soft mt-3">For a long one, tap the key instead of holding it, and tap again when you're done.</p>
        </Empty>
      )}

      {(groups.length > 0 || search) && (
        <div className="dayrow">
          <h2>{heading}</h2>
          <Input type="search" aria-label="Find something you said" placeholder="Find something you said" value={search} onChange={(e) => setSearch(e.target.value)} className="find" />
        </div>
      )}
      {query && history.data?.items.length === 0 && (
        <Empty title={`No dictation contains “${query}”.`}>Try one word, or part of it.</Empty>
      )}
      {groups.map((g, i) => (
        <section key={g.day} aria-label={g.day}>
          {(i > 0 || query) && <h2 className="day">{g.day}</h2>}
          <ul>{g.items.map((rec) => entry(rec))}</ul>
        </section>
      ))}

      {history.data && history.data.total > history.data.items.length && (
        <div className="acts mt-6">
          <Button onClick={() => setLimit((l) => l + PAGE)}>Show more</Button>
          <span className="small soft">
            {history.data.items.length} of {history.data.total.toLocaleString()}
          </span>
        </div>
      )}

      <details className="more">
        <summary>Your numbers</summary>
        <dl className="grid grid-cols-2 gap-6 sm:grid-cols-4">
          <Stat label="Words" value={s ? s.words.toLocaleString() : "–"} sub={s ? `${s.words_today.toLocaleString()} today` : undefined} />
          <Stat label="Dictations" value={s ? s.dictations.toLocaleString() : "–"} />
          <Stat label="Audio" value={s ? (s.audio_ms < 60000 ? `${Math.round(s.audio_ms / 1000)} s` : `${Math.round(s.audio_ms / 60000)} min`) : "–"} />
          <Stat label="Release to paste" value={s?.release_to_paste_p50_ms != null ? `${s.release_to_paste_p50_ms} ms` : "–"} sub="median, last 100" />
          <Stat label="Edits per 100 words" value={m?.edits_per_100_words != null ? m.edits_per_100_words.toFixed(1) : "–"} sub={m ? `last ${plural(m.window, "dictation")}` : undefined} />
          <Stat label="Needed no edit" value={pct(m?.zero_edit_rate ?? null)} />
          <Stat label="Repeated a mistake" value={pct(m?.repeat_error_rate ?? null)} />
          <Stat label="Learned rules" value={m ? m.active_rules.toLocaleString() : "–"} />
        </dl>
        {m && m.candidates > 0 && (
          <p className="mt-4">
            <Link to="/words">Review {plural(m.candidates, "word")} waiting to be learned</Link>
          </p>
        )}
      </details>
    </>
  );
}

/** Longer than this reads better at text size than at headline size. */
const LONG_WORDS = 50;

/** One dictation. The latest one leads the page, open and large; the rest are rows. */
function Dictation({
  rec,
  lead,
  editing,
  onEdit,
  onCancel,
  onSave,
  onDelete,
  onCopy,
  onStar,
}: {
  rec: DictationRecord_Serialize;
  lead: boolean;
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
  const length = clock(rec.audio_ms);
  const about = [rec.app, lead ? `${length}, ${plural(words(text), "word")}` : length, "Copied" in rec.delivery && "copied, not pasted", rec.fin != null && "fixed", rec.saved && "starred"].filter(Boolean).join(", ");
  const quiet = (
    <>
      <Action onClick={() => void play()}>Play</Action>
      <Action onClick={() => void openRedo()}>Try again</Action>
      <Action aria-pressed={rec.saved} onClick={onStar}>
        {rec.saved ? "Unstar" : "Star"}
      </Action>
      <Action onClick={onDelete}>Delete</Action>
    </>
  );

  const body = editing ? (
    <div className="grid gap-3">
      <TextArea
        autoFocus
        aria-label="Fix this dictation"
        className="read"
        value={draft}
        rows={Math.min(12, Math.max(3, Math.ceil(draft.length / 65)))}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") onCancel();
          if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && changed) onSave(draft.trim());
        }}
      />
      <div className="acts">
        <Button variant="main" disabled={!changed} onClick={() => onSave(draft.trim())}>
          Save and learn
        </Button>
        <Button onClick={onCancel}>Cancel</Button>
        <span className="small soft">Ctrl+Enter saves. Esc cancels.</span>
      </div>
    </div>
  ) : (
    <p className={!lead ? "whitespace-pre-line" : words(text) > LONG_WORDS ? "read" : "take-text"}>{text}</p>
  );

  const extras = (
    <>
      {audio !== null && <audio className="mt-3 h-10 w-full" controls autoPlay src={audio} aria-label="Dictation audio" />}
      {redo && (
        <div className="note mt-3">
          <p>Write it down again from the recording.</p>
          <div className="acts">
            <Select aria-label="Speech model for another try" value={redo.model} onChange={(e) => setRedo({ ...redo, model: e.target.value, result: null })}>
              {redo.models.length === 0 && <option value="">No downloaded models</option>}
              {redo.models.map((m) => (
                <option key={m.spec.id} value={m.spec.id}>
                  {m.spec.name}
                </option>
              ))}
            </Select>
            <Button disabled={redo.busy || !redo.model} onClick={() => void runRedo()}>
              {redo.busy ? "Writing…" : "Write it down"}
            </Button>
            <Action onClick={() => setRedo(null)}>Close</Action>
          </div>
          {redo.result != null &&
            (redo.result.trim() === text ? (
              <p className="soft">Same text as before.</p>
            ) : (
              <>
                <Diff before={text} after={redo.result} />
                <Button
                  variant="main"
                  className="justify-self-start"
                  disabled={!redo.result.trim()}
                  onClick={() => {
                    onSave(redo.result!.trim());
                    setRedo(null);
                  }}
                >
                  Use this
                </Button>
              </>
            ))}
        </div>
      )}
    </>
  );

  if (lead)
    return (
      <article aria-label="Latest dictation" className="grid gap-4">
        <p className="small soft">
          {dayLabel(rec.created_at)} at {timeOfDay(rec.created_at)}, {about}
        </p>
        {body}
        {!editing && (
          <div className="acts">
            <Button onClick={onCopy}>Copy</Button>
            <Button onClick={startEdit}>Fix a word</Button>
            {quiet}
          </div>
        )}
        {extras}
      </article>
    );
  return (
    <li className="row">
      <time dateTime={rec.created_at}>{timeOfDay(rec.created_at)}</time>
      <div className="min-w-0">
        {body}
        {!editing && (
          <div className="foot">
            <span className="small soft">{about}</span>
            <span className="acts">
              <Action onClick={onCopy}>Copy</Action>
              <Action onClick={startEdit}>Fix</Action>
              {quiet}
            </span>
          </div>
        )}
        {extras}
      </div>
    </li>
  );
}
