import { useEffect, useRef, useState } from "react";
import { commands } from "@/lib/bindings";
import { errorMessage } from "@/lib/platform";
import { Button, Empty, TextArea, useToast } from "@/dashboard/components/ui";
import { LearnedToast } from "@/dashboard/components/LearnedToast";
import { useLoad } from "@/dashboard/hooks";

/** The latest dictation, open for correction. The fix-last key lands here. */
export function FixLast({ onClose, onSaved }: { onClose: () => void; onSaved: () => void }) {
  const toast = useToast();
  const last = useLoad(() => commands.historyList({ search: null, offset: 0, limit: 1 }));
  const rec = last.data?.items[0];
  const [text, setText] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const box = useRef<HTMLTextAreaElement>(null);
  const value = text ?? (rec ? (rec.fin ?? rec.pasted) : "");

  useEffect(() => {
    if (!rec || !box.current) return;
    box.current.focus();
    box.current.setSelectionRange(box.current.value.length, box.current.value.length);
  }, [rec]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const save = async () => {
    if (!rec || rec.id == null || saving) return;
    setSaving(true);
    try {
      const got = await commands.fixLastApply(rec.id, value);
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
      onSaved();
      onClose();
    } catch (e) {
      toast.push(errorMessage(e), { tone: "error" });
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

  if (last.error) return <p className="alert" role="alert">{last.error}</p>;
  if (last.data && !rec) return <Empty title="Nothing to fix yet">Dictate something first, then press the fix-last key.</Empty>;
  return (
    <section aria-label="Fix the last one" className="grid gap-3">
      <p className="small soft">Correct the text. VoiceFlow learns the fix and copies it, ready to paste.</p>
      <TextArea ref={box} aria-label="Fix last dictation" className="read" rows={6} value={value} disabled={saving} onChange={(e) => setText(e.target.value)} onKeyDown={onKeyDown} />
      <div className="acts">
        <Button variant="main" disabled={saving} onClick={() => void save()}>
          Save and copy
        </Button>
        <Button onClick={onClose}>Cancel</Button>
        <span className="small soft">Enter saves, or Ctrl+Enter when there are several lines. Esc cancels.</span>
      </div>
    </section>
  );
}
