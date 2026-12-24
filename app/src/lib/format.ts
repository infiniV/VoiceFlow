import type { Chord, EngineInfo, Key } from "@/lib/bindings";

/** "1 word", "2 words", "1,204 words". Every count shown to the user goes through this. */
export function plural(n: number, one: string, many = `${one}s`): string {
  return `${n.toLocaleString()} ${n === 1 ? one : many}`;
}

/** Where the loaded speech model runs, in plain words. `backend` is EngineInfo.backend: "cpu", "vulkan:<GPU>", "metal". */
export function engineLabel(info: EngineInfo | null | undefined): string {
  if (!info) return "No model loaded right now. It loads when you dictate.";
  const [kind, ...rest] = info.backend.split(":");
  const device = rest.join(":").trim();
  switch (kind.trim().toLowerCase()) {
    case "cpu":
      return "Running on the processor";
    case "metal":
      return "Running on your Mac's graphics chip";
    case "vulkan":
    case "cuda":
      return device ? `Running on your graphics card (${device})` : "Running on your graphics card";
    default:
      return `Running on ${info.backend}`;
  }
}

export function words(text: string): number {
  const t = text.trim();
  return t ? t.split(/\s+/).length : 0;
}

export function bytes(n: number): string {
  if (n >= 1e9) return `${(n / 1e9).toFixed(1)} GB`;
  if (n >= 1e6) return `${Math.round(n / 1e6)} MB`;
  if (n >= 1e3) return `${Math.round(n / 1e3)} KB`;
  return `${n} B`;
}

export function clock(ms: number, withHours = false): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  const mm = String(m).padStart(2, "0");
  const ss = String(sec).padStart(2, "0");
  return h > 0 || withHours ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
}

/** A place in a recording, or how long it is, the way a player says it: 5:53, 1:02:03. */
export function span(ms: number): string {
  return clock(ms).replace(/^0(\d:)/, "$1");
}

/** How long a meeting was, in words: 42 min, 1 h 08 min. */
export function lasted(ms: number): string {
  const min = Math.round(ms / 60_000);
  if (min < 1) return `${Math.round(ms / 1000)} s`;
  return min < 60 ? `${min} min` : `${Math.floor(min / 60)} h ${String(min % 60).padStart(2, "0")} min`;
}

export function timeOfDay(iso: string): string {
  return new Date(iso).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hour12: false });
}

export function dayLabel(iso: string, now = new Date()): string {
  const d = new Date(iso);
  const start = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((start(now) - start(d)) / 86400000);
  if (diff === 0) return "Today";
  if (diff === 1) return "Yesterday";
  return d.toLocaleDateString([], { weekday: "long", month: "short", day: "numeric" });
}

export function keyLabel(key: Key): string {
  if (typeof key === "string") return key;
  if (key.F !== undefined) return `F${key.F}`;
  if (key.Char !== undefined) return key.Char.toUpperCase();
  return key.Named ?? "?";
}

export function chordLabel(chord: Chord | null | undefined): string {
  return chord && chord.length ? chord.map(keyLabel).join("+") : "Not set";
}

/** Loudness (RMS) as 0 to 1, for a level bar. */
export function levelToAmp(rms: number | null): number {
  if (rms == null || !Number.isFinite(rms) || rms <= 0) return 0;
  return Math.min(1, Math.sqrt(rms) * 1.6);
}

/** "148 of 528 MB", or "900 MB of 1.4 GB". */
export function amount(done: number, total: number): string {
  const all = bytes(total);
  const [n, unit] = bytes(done).split(" ");
  return `${all.endsWith(` ${unit}`) ? n : `${n} ${unit}`} of ${all}`;
}

export function percent(done: number, total: number): number {
  return total > 0 ? Math.min(100, Math.round((done / total) * 100)) : 0;
}

export function rate(bps: number): string {
  return `${bytes(bps)}/s`;
}

export function eta(done: number, total: number, bps: number): string {
  if (bps <= 0 || total <= done) return "";
  const s = Math.round((total - done) / bps);
  return s >= 60 ? `${Math.round(s / 60)} min left` : `${s}s left`;
}
