import type { DictionaryEntry } from "@/lib/bindings";

export function LearnedToast({ entries }: { entries: DictionaryEntry[] }) {
  return (
    <div className="space-y-1">
      {entries.map((e) => (
        <p key={e.id}>
          {e.status === "Candidate" ? "Noted" : "Learned"} <span className="font-medium">“{e.term}”</span>
          {e.heard_as.length > 0 && <span className="text-muted"> (was “{e.heard_as[0]}”)</span>}
          {e.status === "Candidate" && <span className="text-muted">. One more fix and it becomes a rule.</span>}
        </p>
      ))}
    </div>
  );
}
