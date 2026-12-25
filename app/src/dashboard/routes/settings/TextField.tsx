import { useState } from "react";
import { Input, TextArea } from "@/dashboard/components/ui";

/** Text that is saved when the user leaves it, or with Enter on one line. */
export function TextField({ value, onCommit, label, placeholder, multiline, list }: { value: string; onCommit: (v: string) => void; label: string; placeholder?: string; multiline?: boolean; list?: string }) {
  const [draft, setDraft] = useState(value);
  const [prev, setPrev] = useState(value);
  if (prev !== value) {
    setPrev(value);
    setDraft(value);
  }
  const commit = () => draft !== value && onCommit(draft);
  return multiline ? (
    <TextArea aria-label={label} value={draft} placeholder={placeholder} rows={3} onChange={(e) => setDraft(e.target.value)} onBlur={commit} />
  ) : (
    <Input aria-label={label} value={draft} placeholder={placeholder} list={list} onChange={(e) => setDraft(e.target.value)} onBlur={commit} onKeyDown={(e) => e.key === "Enter" && commit()} />
  );
}
