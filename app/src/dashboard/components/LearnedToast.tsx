import { useState } from "react";
import { commands } from "@/lib/bindings";
import type { Suggestion } from "@/lib/bindings";
import { errorMessage } from "@/lib/platform";
import { Action, Button, useToast } from "@/dashboard/components/ui";

/** Asks about each spelling a correction suggested. Unanswered ones keep waiting in Words. */
export function LearnedToast({ suggestions, onAnswered }: { suggestions: Suggestion[]; onAnswered?: () => void }) {
  return (
    <div className="grid gap-3">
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
        Always write “{s.term}” for “{s.heard}”?
      </p>
      <div className="acts mt-1.5">
        <Button disabled={answer === "sending"} onClick={() => void send(true)}>
          Yes
        </Button>
        <Action disabled={answer === "sending"} onClick={() => void send(false)}>
          No
        </Action>
      </div>
    </div>
  );
}
