import { useEffect, useState } from "react";
import type { Chord, Key } from "@/lib/bindings";
import { chordLabel } from "@/lib/format";
import { Action, Keys } from "@/dashboard/components/ui";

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

/** `required`: there is always a key, so it can be changed but not cleared. `ask`: a plain button that says this and leaves out the key. */
export function ChordInput({ value, onChange, label, required, ask }: { value: Chord | null; onChange: (c: Chord | null) => void; label: string; required?: boolean; ask?: string }) {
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
      // Letting go of the Enter that pressed this button is not a shortcut, and must not end the capture.
      if (!acc.length) return;
      onChange(normalizeChord(acc));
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
    <div className="flex flex-wrap items-center gap-x-4">
      <button type="button" className={ask ? "btn" : "keybtn"} aria-label={ask ? undefined : `${label}: ${chordLabel(value)}. Change`} onClick={() => setCapturing(true)}>
        {capturing && !held.length ? "Press the keys…" : ask && !capturing ? ask : <Keys chord={capturing ? normalizeChord(held) : value} />}
        {!capturing && !ask && <span className="act">{value ? "Change" : "Set a key"}</span>}
      </button>
      {value && !capturing && !required && <Action onClick={() => onChange(null)}>Clear</Action>}
    </div>
  );
}
