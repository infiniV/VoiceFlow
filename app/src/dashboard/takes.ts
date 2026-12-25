import type { DictationRecord_Serialize as Take, Outcome } from "@/lib/bindings";
import { clock, dayLabel, timeOfDay, words } from "@/lib/format";

export type { Take };

export const textOf = (t: Take) => t.fin ?? t.pasted;
export const isRunning = (t: Take) => t.outcome === null;

/** "1:48", as in the times next to the paragraphs. */
export const mmss = (ms: number) => clock(ms).replace(/^0/, "");

const KEPT = {
  Quiet: "Stopped after a long silence, so it was not pasted.",
  TimeLimit: "Stopped after 30 minutes, so it was not pasted.",
  MicLost: "The microphone went away, so it was not pasted.",
  DiskError: "The disk would not take more audio, so it was not pasted.",
  Restart: "Recovered after VoiceFlow stopped. It was not pasted.",
  Retry: "Written on the second try. It was not pasted.",
};
export const EMPTY = {
  NoSpeech: "Nothing heard. There was no voice in it.",
  DeadMic: "Nothing heard. The microphone was silent. Is it muted?",
  MissedSpeech: "A voice was heard, but no words were understood.",
};

/** What happened to a take, when that is more than "its text was pasted". `bad`: something went wrong. */
export function whatHappened(t: Take): { says: string; bad: boolean; why?: string } | null {
  const o: Outcome | null = t.outcome;
  const has = textOf(t).trim() !== "";
  if (o === null) return { says: "Still listening, or writing it down.", bad: false };
  if (o === "Delivered") {
    if (!has) return { says: "Nothing was left to paste.", bad: false };
    const d = t.delivery;
    if (d.Copied) return { says: "Copied, not pasted.", bad: false };
    if (d.NotPasted) return { says: d.NotPasted.rest ? "Only the first part was pasted. The rest was copied." : "Copied, not pasted.", bad: false, why: d.NotPasted.reason };
    // The window most likely has it, but this desktop does not say who read it.
    return d.Sent ? { says: "Sent.", bad: false } : null;
  }
  if (o === "Cancelled") return { says: has ? "You cancelled it, so it was not pasted." : "You cancelled this one.", bad: false };
  if (o === "TooShort") return { says: "Too short to write down.", bad: false };
  if (o.Kept) return { says: KEPT[o.Kept.why], bad: false };
  if (o.Empty) {
    if (t.raw.trim()) return { says: "Only filler words, so nothing was left to paste.", bad: false };
    return { says: EMPTY[o.Empty.why], bad: o.Empty.why !== "NoSpeech" };
  }
  return { says: has ? "It could not be pasted." : "No text came back.", bad: true, why: o.Failed?.error };
}

/** Where the text of a take went. `null` for one from before VoiceFlow wrote this down. */
export function whereItWent(t: Take): string | null {
  if (t.sent_to === "Nobody") return "Stayed on this machine";
  if (t.sent_to === "Unknown") return t.after_llm === null ? null : "Text sent to an AI service";
  return `Text sent to ${t.sent_to.Service}`;
}

/** The fix key opens these for another try instead of a correction. `card()` in pill.rs names the key for the same ones. */
export function wantsRetry(t: Take): boolean {
  const o = t.outcome;
  if (!t.has_audio || textOf(t).trim() || typeof o !== "object" || o === null) return false;
  return Boolean(o.Failed) || o.Empty?.why === "MissedSpeech";
}

const DAY_MS = 86_400_000;

/** Whether a take without text can still be saved, and until when. */
export function recordingNote(t: Take): string {
  if (!t.has_audio) return "There is no recording of it.";
  // "Safe" is for words that were lost, not for a silent microphone.
  const start = wantsRetry(t) ? "Your recording is safe, and kept" : "The recording is kept";
  if (t.saved) return `${start} while it is starred.`;
  if (!t.ended_at) return `${start}.`;
  const until = new Date(Date.parse(t.ended_at) + DAY_MS).toISOString();
  const day = dayLabel(until);
  return `${start} until ${day === "Today" ? "today" : "tomorrow"} ${timeOfDay(until)}.`;
}

/** Letters and digits only, so "Lease," and "lease" are the same word. */
const plain = (w: string) => w.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "");

/** How many words on each side of a pause are compared, and how far from where it should be it is looked for. */
const NEAR = 6;
const REACH = 40;

/** Length of the longest common subsequence. */
function common(a: string[], b: string[]): number {
  let row = new Array<number>(b.length + 1).fill(0);
  for (const x of a) {
    const next = [0];
    b.forEach((y, j) => next.push(x === y ? row[j] + 1 : Math.max(row[j + 1], next[j])));
    row = next;
  }
  return row[b.length];
}

/**
 * The text of a take cut at its pauses. The pauses count words of `raw`, and the rules, AI cleanup or a correction may
 * have changed the text since, so each one is looked for by the words around it. One that is not found is left out:
 * a missing paragraph is better than a wrong time.
 */
export function paragraphs(t: Take): { at_ms: number; text: string }[] {
  const text = textOf(t).trim();
  const found = [...text.matchAll(/\S+/g)];
  const shown = found.map((m) => plain(m[0]));
  const raw = t.raw.split(/\s+/).filter(Boolean).map(plain);
  const out: { at_ms: number; text: string }[] = [];
  let from = 0;
  let at_ms = 0;
  let last = 0;
  let shift = 0;
  for (const p of t.pauses) {
    const before = raw.slice(Math.max(0, p.word - NEAR), p.word);
    const after = raw.slice(p.word, p.word + NEAR);
    let best = { score: 0, at: -1 };
    for (let at = Math.max(last + 1, p.word + shift - REACH); at <= Math.min(shown.length - 1, p.word + shift + REACH); at++) {
      const alike = common(before, shown.slice(Math.max(0, at - NEAR), at)) + common(after, shown.slice(at, at + NEAR));
      if (alike * 2 < before.length + after.length) continue;
      const score = alike + (shown[at] === after[0] ? 0.5 : 0) + (/[.!?…,;:。！？]$/.test(found[at - 1][0]) ? 0.5 : 0) - Math.abs(at - p.word - shift) / 50;
      if (score > best.score) best = { score, at };
    }
    if (best.at < 0) continue;
    const cut = found[best.at].index;
    out.push({ at_ms, text: text.slice(from, cut).trim() });
    [from, at_ms, last, shift] = [cut, p.at_ms, best.at, best.at - p.word];
  }
  out.push({ at_ms, text: text.slice(from).trim() });
  return out;
}

const WORD = /[\p{L}\p{N}\p{M}]+/gu;
const fold = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/** `text` in pieces, `hit` where a word starts with one of the words of `query`, the way the search itself matches. */
export function marks(text: string, query: string): { text: string; hit: boolean }[] {
  const terms = (query.match(WORD) ?? []).map(fold);
  const out: { text: string; hit: boolean }[] = [];
  let from = 0;
  for (const m of text.matchAll(WORD)) {
    const word = fold(m[0]);
    if (!terms.some((q) => word.startsWith(q))) continue;
    if (m.index > from) out.push({ text: text.slice(from, m.index), hit: false });
    out.push({ text: m[0], hit: true });
    from = m.index + m[0].length;
  }
  if (from < text.length) out.push({ text: text.slice(from), hit: false });
  return out;
}

/** A sentence longer than this is cut down to the words around the match. */
const LONGEST = 260;
const BEFORE = 90;

/** The sentence where `query` matches best, with "…" where text was left out. The start of the text if none does. */
export function excerpt(text: string, query: string): string {
  const all = text.trim();
  const sentences = [...all.matchAll(/\S[^\n]*?(?:[.!?…]+["'”’)\]]*(?=\s|$)|[。！？]+|(?=\n|$))/gu)];
  const hits = (s: string) => new Set(marks(s, query).filter((m) => m.hit).map((m) => fold(m.text))).size;
  let best = { from: 0, to: 0, hits: -1 };
  for (const s of sentences) {
    const n = hits(s[0]);
    if (n > best.hits) best = { from: s.index, to: s.index + s[0].length, hits: n };
  }
  let { from, to } = best;
  if (to - from > LONGEST) {
    const first = marks(all.slice(from, to), query)[0];
    const at = from + (first && !first.hit && best.hits > 0 ? first.text.length : 0);
    if (at - from > BEFORE) from = all.indexOf(" ", at - BEFORE) + 1;
    if (to - from > LONGEST) to = all.lastIndexOf(" ", from + LONGEST);
  }
  return `${from > 0 ? "… " : ""}${all.slice(from, to)}${to < all.length ? " …" : ""}`;
}

export const isLong = (text: string) => words(text) > 45;

export type DiffPart = { text: string; kind: "same" | "add" | "del" };

/** Word-level diff (LCS) from `a` to `b`. */
export function wordDiff(a: string, b: string): DiffPart[] {
  const x = a.split(/\s+/).filter(Boolean);
  const y = b.split(/\s+/).filter(Boolean);
  const lcs = Array.from({ length: x.length + 1 }, () => new Uint16Array(y.length + 1));
  for (let i = x.length - 1; i >= 0; i--) for (let j = y.length - 1; j >= 0; j--) lcs[i][j] = x[i] === y[j] ? lcs[i + 1][j + 1] + 1 : Math.max(lcs[i + 1][j], lcs[i][j + 1]);
  const out: DiffPart[] = [];
  const push = (text: string, kind: DiffPart["kind"]) => {
    const last = out[out.length - 1];
    if (last && last.kind === kind) last.text += ` ${text}`;
    else out.push({ text, kind });
  };
  let i = 0;
  let j = 0;
  while (i < x.length || j < y.length) {
    if (i < x.length && j < y.length && x[i] === y[j]) {
      push(x[i], "same");
      i++;
      j++;
    } else if (j < y.length && (i >= x.length || lcs[i][j + 1] >= lcs[i + 1][j])) push(y[j++], "add");
    else push(x[i++], "del");
  }
  return out;
}
