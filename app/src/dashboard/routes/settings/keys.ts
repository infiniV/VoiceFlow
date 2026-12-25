import type { Chord, Settings_Deserialize, Settings_Serialize } from "@/lib/bindings";
import { chordLabel } from "@/lib/format";
import { useToast } from "@/dashboard/components/ui";

export type KeyField = "hold" | "toggle" | "fix_last" | "paste_last" | "language_hold";
const KEYS: Record<KeyField, string> = { hold: "“Talk”", toggle: "“Talk”", fix_last: "“Fix the last one”", paste_last: "“Paste the last one again”", language_hold: "your second language" };
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** `changed` runs after a save: what the desktop needs depends on the key. */
export function useKeys(s: Settings_Serialize, save: (p: Settings_Deserialize) => Promise<unknown>, changed: () => Promise<void>) {
  const toast = useToast();
  /** Saves a key, unless another row has it. The hands-free key gives way to the talk key: they do the same. */
  const setKey = async (field: KeyField, chord: Chord | null, also: Settings_Deserialize["hotkeys"] = {}) => {
    const holder = chord && (Object.keys(KEYS) as KeyField[]).find((k) => k !== field && !(k in also) && same(s.hotkeys[k], chord));
    if (holder) return toast.push(`${chordLabel(chord)} is already the key for ${KEYS[holder]}.`, { tone: "error" });
    if (await save({ hotkeys: { ...also, [field]: chord } })) void changed();
  };
  const { hold, toggle } = s.hotkeys;
  const setTalk = (chord: Chord | null) => void setKey("hold", chord, !hold || same(chord, toggle) ? { toggle: null } : {});
  return { setKey, setTalk };
}
