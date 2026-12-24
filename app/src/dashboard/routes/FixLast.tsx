import { useEffect, useRef, useState } from "react";
import { useLocation, useNavigate } from "react-router";
import { commands } from "@/lib/bindings";
import type { DictionaryEntry } from "@/lib/bindings";
import { errorMessage } from "@/lib/platform";
import { Button, Empty, useToast } from "@/dashboard/components/ui";
import { LearnedToast } from "@/dashboard/components/LearnedToast";
import { useLoad } from "@/dashboard/hooks";

const CLOSE_AFTER_MS = 1500;

export function FixLastPage() {
  const toast = useToast();
  const navigate = useNavigate();
  const location = useLocation();
  const last = useLoad(() => commands.historyList({ search: null, offset: 0, limit: 1 }));
  const rec = last.data?.items[0];
  const [text, setText] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [learned, setLearned] = useState<DictionaryEntry[] | null>(null);
  const box = useRef<HTMLTextAreaElement>(null);
  const closeTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const original = rec ? (rec.fin ?? rec.pasted) : "";
  const value = text ?? original;

  const close = () => {
    if (location.key === "default") navigate("/", { replace: true });
    else navigate(-1);
  };

  useEffect(() => {
    if (rec && box.current) {
      box.current.focus();
      box.current.select();
    }
  }, [rec]);

  useEffect(() => () => clearTimeout(closeTimer.current), []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        close();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const save = async () => {
    if (!rec || rec.id == null || saving) return;
    setSaving(true);
    try {
      const got = await commands.fixLastApply(rec.id, value);
      setLearned(got);
      if (got.length) {
        toast.push(<LearnedToast entries={got} />, {
          ms: 9000,
          action: {
            label: "Undo",
            run: () => {
              void Promise.all(got.map((e) => commands.dictionarySetStatus(e.id, "Rejected"))).then(
                () => toast.push("Forgot it. VoiceFlow won't learn that again."),
                (e) => toast.push(errorMessage(e), { tone: "error" }),
              );
            },
          },
        });
      } else {
        toast.push("Copied. Nothing new to learn from that fix.");
      }
      closeTimer.current = setTimeout(close, CLOSE_AFTER_MS);
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
    } finally {
      setSaving(false);
    }
  };

  const onKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key !== "Enter" || e.shiftKey) return;
    if (e.ctrlKey || e.metaKey || !value.includes("\n")) {
      e.preventDefault();
      void save();
    }
  };

  return (
    <div className="mx-auto flex h-full max-w-2xl flex-col justify-center gap-4 px-8 py-10">
      <div>
        <h1 className="font-display text-2xl font-medium">Fix last dictation</h1>
        <p className="mt-1 text-sm text-muted">Correct the text. VoiceFlow learns the fix and copies it to the clipboard.</p>
      </div>
      {last.error && <p className="text-sm text-danger">{last.error}</p>}
      {last.data && !rec && <Empty title="Nothing to fix yet">Dictate something first, then press the fix-last hotkey.</Empty>}
      {rec && (
        <>
          <textarea
            ref={box}
            aria-label="Fix last dictation"
            className="min-h-32 w-full resize-y rounded-lg border border-line bg-surface px-4 py-3 text-base leading-relaxed outline-none focus:border-accent"
            value={value}
            disabled={saving || learned !== null}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={onKeyDown}
          />
          {learned && learned.length > 0 && <LearnedToast entries={learned} />}
          <div className="flex items-center justify-between gap-3">
            <p className="font-mono text-[11px] text-muted">Enter to save · Ctrl+Enter for multi-line · Esc to close</p>
            <div className="flex gap-2">
              <Button onClick={close}>Close</Button>
              <Button variant="primary" disabled={saving || learned !== null} onClick={() => void save()}>
                Save and copy
              </Button>
            </div>
          </div>
        </>
      )}
    </div>
  );
}
