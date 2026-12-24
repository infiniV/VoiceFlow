import { useState } from "react";
import { commands } from "@/lib/bindings";
import type { Suggestion } from "@/lib/bindings";
import { errorMessage } from "@/lib/platform";
import { Button, useToast } from "@/dashboard/components/ui";

/** Asks about each spelling a correction suggested. Unanswered ones keep waiting in the Dictionary. */
export function LearnedToast({ suggestions, onAnswered }: { suggestions: Suggestion[]; onAnswered?: () => void }) {
  return (
    <div className="space-y-2">
      {suggestions.map((s) => (
        <Ask key={s.id} suggestion={s} onAnswered={onAnswered} />
      ))}
    </div>
  );
}

function Ask({ suggestion: s, onAnswered }: { suggestion: Suggestion; onAnswered?: () => void }) {
  const toast = useToast();
  const [answer, setAnswer] = useState<"yes" | "no" | "sending" | null>(null);

  const send = async (yes: boolean) => {
    setAnswer("sending");
    try {
      await commands.suggestionAnswer(s.id, yes);
      setAnswer(yes ? "yes" : "no");
      onAnswered?.();
    } catch (e) {
      setAnswer(null);
      toast.push(errorMessage(e), { tone: "error" });
    }
  };

  if (answer === "yes") return <p>From now on “{s.heard}” becomes “{s.term}”.</p>;
  if (answer === "no") return <p>“{s.heard}” stays as it is.</p>;
  return (
    <div>
      <p>
        Always write <span className="font-medium">“{s.term}”</span> for “{s.heard}”?
      </p>
      <div className="mt-1.5 flex gap-2">
        <Button size="sm" disabled={answer === "sending"} onClick={() => void send(true)}>
          Yes
        </Button>
        <Button size="sm" variant="ghost" disabled={answer === "sending"} onClick={() => void send(false)}>
          No
        </Button>
      </div>
    </div>
  );
}
