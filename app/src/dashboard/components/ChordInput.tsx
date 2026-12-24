import { useEffect, useState } from "react";
import type { Chord, Key } from "@/lib/bindings";
import { chordLabel } from "@/lib/format";
import { Button } from "@/dashboard/components/ui";

const MODS: Record<string, Key> = { Control: "Ctrl", Shift: "Shift", Alt: "Alt", Meta: "Super", OS: "Super", Super: "Super" };
const ORDER: string[] = ["Ctrl", "Shift", "Alt", "Super", "Fn"];
const NAMED: Record<string, Key> = {
  " ": { Named: "Space" },
  Insert: { Named: "Insert" },
  Pause: { Named: "Pause" },
  ScrollLock: { Named: "ScrollLock" },
  CapsLock: { Named: "CapsLock" },
  Escape: { Named: "Escape" },
  Enter: { Named: "Enter" },
  Tab: { Named: "Tab" },
};

export function keyFromEvent(e: { key: string; code: string }): Key | null {
  if (e.code === "ControlRight") return { Named: "RightCtrl" };
  if (e.code === "AltRight") return { Named: "RightAlt" };
  if (MODS[e.key]) return MODS[e.key];
  if (NAMED[e.key]) return NAMED[e.key];
  const f = /^F(\d{1,2})$/.exec(e.key);
  if (f) return { F: Number(f[1]) };
  if (e.key.length === 1) return { Char: e.key.toLowerCase() };
  return null;
}

export function normalizeChord(keys: Key[]): Chord {
  const mods = ORDER.filter((m) => keys.includes(m as Key)) as Key[];
  const rest = keys.filter((k) => typeof k !== "string");
  return [...mods, ...rest.slice(-1)];
}

export function ChordInput({ value, onChange, label }: { value: Chord | null; onChange: (c: Chord | null) => void; label: string }) {
  const [capturing, setCapturing] = useState(false);
  const [held, setHeld] = useState<Key[]>([]);
  useEffect(() => {
    if (!capturing) return;
    let acc: Key[] = [];
    const down = (e: KeyboardEvent) => {
      e.preventDefault();
      if (e.key === "Escape" && acc.length === 0) {
        setCapturing(false);
        return;
      }
      const k = keyFromEvent(e);
      if (k && !acc.some((x) => JSON.stringify(x) === JSON.stringify(k))) acc = [...acc, k];
      setHeld(acc);
    };
    const up = (e: KeyboardEvent) => {
      e.preventDefault();
      if (acc.length) onChange(normalizeChord(acc));
      setCapturing(false);
      setHeld([]);
    };
    window.addEventListener("keydown", down, true);
    window.addEventListener("keyup", up, true);
    return () => {
      window.removeEventListener("keydown", down, true);
      window.removeEventListener("keyup", up, true);
    };
  }, [capturing, onChange]);
  return (
    <div className="flex items-center gap-2">
      <button
        type="button"
        aria-label={label}
        onClick={() => setCapturing(true)}
        className={`h-9 min-w-36 rounded-md border px-3 font-mono text-sm transition-colors ${capturing ? "border-accent text-accent-ink" : "border-line bg-surface hover:border-fg/20"}`}
      >
        {capturing ? (held.length ? chordLabel(normalizeChord(held)) : "Press keys…") : chordLabel(value)}
      </button>
      {value && !capturing && (
        <Button size="sm" variant="ghost" onClick={() => onChange(null)}>
          Clear
        </Button>
      )}
    </div>
  );
}
