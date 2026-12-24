import { useEffect, useMemo, useRef, useState } from "react";
import { useLocation, useNavigate } from "react-router";
import { commands, events } from "@/lib/bindings";
import { dayLabel } from "@/lib/format";
import { copyText, errorMessage } from "@/lib/platform";
import { Button, Empty, Input, Keys, useToast } from "@/dashboard/components/ui";
import { LearnedToast } from "@/dashboard/components/LearnedToast";
import { Light } from "@/dashboard/components/Light";
import { TakeView } from "@/dashboard/components/TakeView";
import type { TakeActions, Try } from "@/dashboard/components/TakeView";
import { useEvent, useFocusNext, useLoad } from "@/dashboard/hooks";
import { usePlayer } from "@/dashboard/player";
import { useSettings } from "@/dashboard/settings";
import { isRunning, textOf, wantsRetry } from "@/dashboard/takes";
import type { Take } from "@/dashboard/takes";

const PAGE = 50;

const NO_TEXT: Record<string, string> = {
  no_speech: "There are still no words in it.",
  model_missing: "The speech model is not downloaded. Get it in Settings, or pick another one here.",
  no_audio: "The recording is gone.",
  busy: "It is still being written down. Wait a moment.",
};

function whyNoText(e: unknown): string {
  const code = e && typeof e === "object" && "code" in e ? String(e.code) : "";
  return NO_TEXT[code] ?? errorMessage(e);
}

export function DictationPage() {
  const toast = useToast();
  const navigate = useNavigate();
  const location = useLocation();
  const { settings } = useSettings();
  const [search, setSearch] = useState("");
  const [asked, setAsked] = useState("");
  const [limit, setLimit] = useState(PAGE);
  const history = useLoad(async () => ({ ...(await commands.historyList({ search: asked || null, offset: 0, limit })), query: asked }), `${limit}:${asked}`);
  // What the list on screen was read for, so an old list never shows as the result of a new search.
  const query = history.data?.query ?? "";
  const { reload, setData } = history;
  const [edit, setEdit] = useState<{ id: number; draft: string } | null>(null);
  const [saving, setSaving] = useState(false);
  const [tries, setTries] = useState<Record<number, Try | undefined>>({});
  const player = usePlayer((says) => {
    toast.push(says, { tone: "error" });
    void reload();
  });
  const find = useRef<HTMLInputElement>(null);
  const focusNext = useFocusNext();

  useEvent(events.takeEvent, () => void reload());
  useEvent(events.phaseEvent, (p) => p === "Idle" && void reload());

  useEffect(() => {
    const t = setTimeout(() => setAsked(search.trim()), 200);
    return () => clearTimeout(t);
  }, [search]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const typing = e.target instanceof HTMLElement && e.target.closest("input, textarea, select");
      if (!(e.key === "/" && !typing) && !(e.key === "f" && (e.ctrlKey || e.metaKey) && !e.altKey)) return;
      if (!find.current) return;
      e.preventDefault();
      find.current.focus();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // The fix key opens /?fix, also while this page is open. The list is read first: the page may be behind.
  const fixing = new URLSearchParams(location.search).has("fix");
  useEffect(() => {
    if (!fixing) return;
    let gone = false;
    commands
      .historyList({ search: null, offset: 0, limit: PAGE })
      .then((page) => {
        if (gone) return;
        setSearch("");
        setAsked("");
        setData({ ...page, query: "" });
        const items: Take[] = page.items;
        const last = items.find((t) => !isRunning(t));
        const text = items.find((t) => textOf(t).trim());
        if (last && wantsRetry(last)) focusNext(`[data-take="${last.id}"] [data-do="retry"]`);
        else if (text?.id != null) setEdit({ id: text.id, draft: textOf(text) });
        else toast.push("Nothing to fix yet. Dictate something first.");
      })
      // The list below says why it could not be read.
      .catch(() => {})
      .finally(() => !gone && navigate("/", { replace: true }));
    return () => {
      gone = true;
    };
  }, [fixing, location.key, navigate, setData, toast, focusNext]);

  const items: Take[] | undefined = history.data?.items;
  const latest = query ? undefined : items?.find((t) => !isRunning(t));
  const groups = useMemo(() => {
    const out: { day: string; items: Take[] }[] = [];
    for (const item of (items ?? []).filter((t) => t !== latest)) {
      const day = dayLabel(item.created_at);
      const last = out[out.length - 1];
      if (last && last.day === day) last.items.push(item);
      else out.push({ day, items: [item] });
    }
    return out;
  }, [items, latest]);

  const change = (id: number, to: Partial<Take>) => setData((page) => page && { ...page, items: page.items.map((h) => (h.id === id ? { ...h, ...to } : h)) });
  const fail = (e: unknown) => toast.push(errorMessage(e), { tone: "error" });
  const setTry = (id: number, to: Try | undefined) => setTries((all) => ({ ...all, [id]: to }));
  const copy = (text: string, says = "Copied") => copyText(text).then(() => toast.push(says), fail);

  /** Keeps a corrected text and asks about what it taught. `write` stores it. */
  const correct = async (id: number, fin: string, says: string, write: typeof commands.historyEdit) => {
    setSaving(true);
    try {
      const learned = await write(id, fin);
      change(id, { fin });
      setEdit((e) => (e?.id === id ? null : e));
      setTry(id, undefined);
      focusNext(`[data-take="${id}"] [data-do="fix"]`);
      if (learned.length) toast.push(<LearnedToast suggestions={learned} />, { ms: 12000 });
      else toast.push(says);
    } catch (e) {
      toast.push(`Could not save: ${errorMessage(e)}`, { tone: "error" });
    } finally {
      setSaving(false);
    }
  };

  const tryAgain = async (take: Take, id: number, model?: string) => {
    setTry(id, { busy: true });
    try {
      const text = await commands.historyRetranscribe(id, model ?? null);
      if (textOf(take).trim()) return setTry(id, { busy: false, text });
      // The row had no text, so it kept this one.
      await reload();
      setTry(id, undefined);
      focusNext(`[data-take="${id}"] button`);
    } catch (e) {
      setTry(id, { busy: false, error: whyNoText(e) });
      void reload();
    }
  };

  const remove = async (id: number) => {
    const all = [...document.querySelectorAll<HTMLElement>("[data-take]")].map((el) => el.dataset.take);
    const at = all.indexOf(String(id));
    try {
      if (player.playing?.id === id) player.stop();
      await commands.historyDelete(id);
      const next = all[at + 1] ?? all[at - 1];
      if (next) focusNext(`[data-take="${next}"] button`);
      setData((page) => page && { ...page, items: page.items.filter((h) => h.id !== id), total: page.total - 1 });
    } catch (e) {
      fail(e);
    }
  };

  const star = async (id: number, saved: boolean) => {
    change(id, { saved });
    try {
      await commands.historySetSaved(id, saved);
    } catch (e) {
      change(id, { saved: !saved });
      fail(e);
    }
  };

  const view = (take: Take, lead = false) => {
    const id = take.id ?? -1;
    const on: TakeActions = {
      copy: (text) => void copy(text),
      edit: () => setEdit({ id, draft: textOf(take) }),
      type: (draft) => setEdit({ id, draft }),
      save: () => edit && void correct(id, edit.draft.trim(), "Saved and copied.", commands.fixLastApply),
      cancel: () => {
        setEdit(null);
        focusNext(`[data-take="${id}"] [data-do="fix"]`);
      },
      play: (from) => void player.play(id, from),
      stop: player.stop,
      tryAgain: (model) => void tryAgain(take, id, model),
      use: (text) => void correct(id, text, "Saved.", commands.historyEdit),
      closeTry: () => setTry(id, undefined),
      star: () => void star(id, !take.saved),
      remove: () => void remove(id),
    };
    return (
      <TakeView
        key={id}
        take={take}
        lead={lead}
        query={query}
        draft={edit?.id === id ? edit.draft : null}
        saving={saving}
        playing={player.playing?.id === id ? player.playing : null}
        second={tries[id]}
        on={on}
      />
    );
  };
  const heading = query ? "Found" : groups[0]?.day === "Today" ? "Earlier today" : groups[0]?.day;

  return (
    <>
      <Light scene="dictation" className="light under-header" />
      <h1 className="sr-only">Dictation</h1>
      {latest && view(latest, true)}

      {history.error && (
        <div role="alert" className="note bad">
          <h2>Your dictations couldn't be opened</h2>
          <p>{history.error}</p>
          <Button className="justify-self-start" onClick={() => void reload()}>
            Try again
          </Button>
        </div>
      )}
      {!history.data && !history.error && <p role="status" className="soft">Opening your dictations…</p>}
      {history.data?.total === 0 && !query && (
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
          <Input
            ref={find}
            type="search"
            aria-label="Find something you said"
            placeholder="Find something you said"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            onKeyDown={(e) => e.key === "Escape" && setSearch("")}
            className="find"
          />
        </div>
      )}
      {query && history.data && (
        <p role="status" className="sr-only">
          {history.data.total} found
        </p>
      )}
      {query && items?.length === 0 && <Empty title={`No dictation contains “${query}”.`}>Try one word, or part of it.</Empty>}
      {groups.map((g, i) => (
        <section key={g.day} aria-label={g.day}>
          {(i > 0 || query) && <h2 className="day">{g.day}</h2>}
          <ul>{g.items.map((take) => view(take))}</ul>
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
    </>
  );
}
