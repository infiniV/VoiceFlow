import type { DictionaryEntry } from "@/lib/bindings";

export function LearnedToast({ entries }: { entries: DictionaryEntry[] }) {
  return (
    <>
      {entries.map((e) => (
        <p key={e.id}>
          {e.status === "Candidate" ? "Noted" : "Learned"} “{e.term}”{e.heard_as.length > 0 && <span> (was “{e.heard_as[0]}”)</span>}
          {e.status === "Candidate" && ". One more fix and it becomes a rule."}
        </p>
      ))}
    </>
  );
}
