/** Not for writing text: they listen, speak, draw or compare. */
const OTHER = /embed|audio|realtime|transcri|tts|whisper|speech|image|dall|sora|video|search|moderation|rerank|guard|codex|babbage|davinci|instruct-0914/i;
const DATED = /\d{4}-?\d{2}-?\d{2}|preview/;
/** What services call their quick models, best first. A rewrite has to be done before the user looks up. */
const QUICK = ["mini", "flash", "haiku", "small", "nano", "lite"].map((w) => new RegExp(`(^|[-:/_.])${w}($|[-:/_.])`));

/** A quick text model from what a service offers, or null when it has none. A local program lists what is installed. */
export function pickModel(ids: readonly string[]): string | null {
  const text = ids.filter((id) => !OTHER.test(id) && !/^o\d/.test(id));
  const lasting = text.filter((id) => !DATED.test(id));
  const from = lasting.length ? lasting : text;
  for (const quick of QUICK) {
    const hits = from.filter((id) => quick.test(id));
    if (hits.length) return hits.sort((a, b) => b.localeCompare(a, "en", { numeric: true }))[0];
  }
  return from[0] ?? null;
}
