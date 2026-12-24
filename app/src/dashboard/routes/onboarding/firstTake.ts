/**
 * The gate of setup. It passes only on text from a dictation that began here, by the talk key, and that is in the box.
 * Typed text, pasted text and the end of an older take change nothing.
 */
import type { Delivery_Serialize as Delivery, DictationId, Outcome, PhaseEvent } from "@/lib/bindings";
import { EMPTY } from "@/dashboard/takes";

/**
 * How the text got into the box: by the paste keys, or written there by the page because all of it or the end of it was
 * only copied, or because it came late. `why` is the app's reason for not pasting.
 */
export type Written = { text: string; how: "pasted" | "copied" | "part" | "late"; why?: string };

type Now =
  | { is: "waiting" | "listening" | "writing" | "kept" }
  /** The app says it pasted `text`; the box has not seen it yet. */
  | { is: "landing"; text: string }
  | { is: "elsewhere"; text: string }
  | { is: "nothing"; says: string };

export type FirstTake = {
  now: Now;
  /** The real talk key was heard. */
  key: boolean;
  /** Takes that began here and have not ended. */
  running: number;
  last: number | null;
  /** What was pasted into the box since the last take began. */
  pasted: string;
  /** Takes made before the speech model was here. The app writes them down when it is. */
  kept: DictationId[];
  /** A take whose text went to history. The page has to fetch it. */
  fetch: DictationId | null;
  written: Written | null;
};

export type Happened =
  | { type: "phase"; phase: PhaseEvent }
  | { type: "paste"; text: string }
  | { type: "delivered"; text: string; delivery: Delivery }
  | { type: "ended"; id: DictationId | null; outcome: Outcome }
  | { type: "waited" }
  | { type: "found"; ids: DictationId[] }
  | { type: "fetched"; id: DictationId; text: string };

export const start: FirstTake = { now: { is: "waiting" }, key: false, running: 0, last: null, pasted: "", kept: [], fetch: null, written: null };

const same = (s: string) => s.split(/\s+/).filter(Boolean).join(" ");
const landed = (s: FirstTake, text: string) => same(text) !== "" && same(s.pasted).includes(same(text));

/** Failed only because the speech model is still on its way. `take/decode.rs` has the words. */
export const waitsForModel = (o: Outcome | null) => typeof o === "object" && o !== null && !!o.Failed?.error.endsWith("is not downloaded");

/** Whether the app believes it pasted. The box knows better. An outcome that is missing here does not compile. */
const PASTED: Record<keyof Delivery, boolean> = { Pasted: true, Sent: true, Copied: false, NotPasted: false };

/** Once a paste has landed, pasting is known to work, however a later one ends. */
const write = (s: FirstTake, text: string, how: Written["how"], why?: string): FirstTake => ({
  ...s,
  now: { is: "waiting" },
  written: s.written?.how === "pasted" ? { text, how: "pasted" } : { text, how, why },
});
const rest = (s: FirstTake): FirstTake => ({ ...s, now: { is: s.kept.length ? "kept" : "waiting" } });

function phase(s: FirstTake, p: PhaseEvent): FirstTake {
  if (typeof p !== "object") return s;
  if (p.Recording) {
    if (p.Recording.s === s.last) return s;
    return { ...s, now: { is: "listening" }, key: true, running: s.running + 1, last: p.Recording.s, pasted: "" };
  }
  return s.running > 0 && !p.Starting && s.now.is === "listening" ? { ...s, now: { is: "writing" } } : s;
}

function ended(s: FirstTake, id: DictationId | null, o: Outcome): FirstTake {
  const late = id !== null && s.kept.includes(id);
  if (!late && s.running === 0) return s;
  const next = late ? { ...s, kept: s.kept.filter((k) => k !== id) } : { ...s, running: s.running - 1 };
  if (id !== null && waitsForModel(o)) return rest({ ...next, kept: [...next.kept, id] });
  // `delivered` has already said how it went.
  if (o === "Delivered") return next.now.is === "writing" ? rest(next) : next;
  if (o === "Cancelled") return rest(next);
  const nothing = (says: string): FirstTake => ({ ...next, now: { is: "nothing", says } });
  if (o === "TooShort") return nothing("That was too short to hear anything.");
  if (o.Kept) return { ...next, fetch: id };
  if (o.Empty) return nothing(EMPTY[o.Empty.why]);
  return nothing("No text came back.");
}

export function step(s: FirstTake, e: Happened): FirstTake {
  switch (e.type) {
    case "phase":
      return phase(s, e.phase);
    case "paste": {
      const next = { ...s, pasted: s.pasted + e.text };
      return next.now.is === "landing" && landed(next, next.now.text) ? write(next, next.now.text, "pasted") : next;
    }
    case "delivered":
      if (s.running === 0 || !same(e.text)) return s;
      if (!PASTED[Object.keys(e.delivery)[0] as keyof Delivery]) return write(s, e.text, e.delivery.NotPasted?.rest ? "part" : "copied", e.delivery.NotPasted?.reason);
      return landed(s, e.text) ? write(s, e.text, "pasted") : { ...s, now: { is: "landing", text: e.text } };
    case "ended":
      return ended(s, e.id, e.outcome);
    case "waited":
      return s.now.is === "landing" ? { ...s, now: { is: "elsewhere", text: s.now.text } } : s;
    case "found":
      return s.now.is === "waiting" ? rest({ ...s, kept: [...new Set([...s.kept, ...e.ids])] }) : { ...s, kept: [...new Set([...s.kept, ...e.ids])] };
    case "fetched":
      if (s.fetch !== e.id) return s;
      return same(e.text) ? write({ ...s, fetch: null }, e.text, "late") : { ...s, fetch: null, now: { is: "nothing", says: "No text came back." } };
  }
}
