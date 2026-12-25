import { commands, events } from "@/lib/bindings";
import type { Overlay } from "./view";

/**
 * Keeps the pill equal to what the app says. The app sends every change, but a page that loads during a take has missed
 * some, so it asks once it listens. An event that arrives meanwhile is newer than the answer.
 */
export async function connect(overlay: Overlay): Promise<void> {
  let changes = 0;
  const ask = async () => {
    const before = changes;
    const now = await commands.pillState();
    if (changes === before) overlay.show(now);
  };
  await Promise.all([
    events.pillEvent.listen((e) => {
      changes++;
      overlay.show(e.payload);
    }),
    events.levelEvent.listen((e) => overlay.level(e.payload.rms)),
    events.wordsEvent.listen((e) => overlay.words(e.payload.text)),
  ]);
  await ask();
  // A page the system had put to sleep may have missed events too.
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible") ask().catch((e) => console.error("pill state", e));
  });
}
