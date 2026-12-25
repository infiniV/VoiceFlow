import { events } from "@/lib/bindings";
import type { Pill_Serialize as Pill, PillEvent_Serialize as PillEvent } from "@/lib/bindings";

const take = { elapsed_ms: 3_000, latched: false, quiet: false, finish: [{ F: 9 }] };

/** Every picture the pill has, by the name scripts/pill-check.mjs opens it with: `overlay.html?pill=<name>`. */
export const PILLS = {
  hidden: "Hidden",
  recording: { Recording: take },
  "recording-long": { Recording: { ...take, elapsed_ms: 84_000 } },
  "recording-tapped": { Recording: { ...take, elapsed_ms: 84_000, latched: true } },
  "recording-quiet": { Recording: { ...take, elapsed_ms: 130_000, quiet: true } },
  "recording-wide": { Recording: { ...take, elapsed_ms: 1_199_000, latched: true, finish: ["Ctrl", "Super"] } },
  "recording-live": { Recording: take },
  "recording-live-tapped": { Recording: { ...take, elapsed_ms: 84_000, latched: true } },
  writing: "Writing",
  sent: "Sent",
  "not-pasted": { Copied: { press: "CtrlV", failed: true } },
  "not-pasted-terminal": { Copied: { press: "CtrlShiftV", failed: true } },
  "not-pasted-rest": { Rest: { press: "CtrlShiftV" } },
  "no-words": { NoText: { voice: true, kept: true, retry: ["Ctrl", "Alt", { Char: "f" }] } },
  "no-text": { NoText: { voice: false, kept: true, retry: ["Ctrl", "Alt", { Char: "f" }] } },
  "no-text-kept": { NoText: { voice: false, kept: true, retry: null } },
  "no-text-lost": { NoText: { voice: false, kept: false, retry: null } },
  "kept-quiet": { Kept: { why: "Quiet" } },
  "kept-limit": { Kept: { why: "TimeLimit" } },
  "kept-mic": { Kept: { why: "MicLost" } },
  "kept-disk": { Kept: { why: "DiskError" } },
  "kept-restart": { Kept: { why: "Restart" } },
  silent: { Silent: { mic: "Blue Yeti" } },
  "silent-wide": { Silent: { mic: "HD Pro Webcam C920 Analog Stereo, back of the desk" } },
  nothing: "NothingHeard",
  "no-mic": "NoMic",
  "other-mic": { OtherMic: { using: "Built-in Audio Analog Stereo" } },
} satisfies Record<string, Pill>;

export type PillName = keyof typeof PILLS;

export const pillFixture = (name: PillName): PillEvent => ({ pill: PILLS[name], still: false });

const query = new URLSearchParams(location.search);
export const pillShown = (): PillEvent => pillFixture((query.get("pill") as PillName | null) ?? "hidden");

/** What somebody might say, in the pieces and at the pace the words come in. A number is a pause in milliseconds. */
const LIVE: readonly (string | number)[] = [
  "So the", " tomatoes", " need more", " sun than", " I thought.", 700, " Let's move", " them to the", " south wall", " and plant", " the beans", " where", " they were.", 900,
  " Water", " both beds", " in the", " evening,", " not at", " noon,", " and leave", " the herbs", " alone.",
];

/** Says LIVE over and over; with `&words=stop` once. */
function playWords(): void {
  let i = 0;
  const next = () => {
    if (i === LIVE.length && query.get("words") === "stop") return;
    const piece = LIVE[i++ % LIVE.length];
    if (typeof piece === "number") return void setTimeout(next, piece);
    void events.wordsEvent.emit({ text: piece });
    setTimeout(next, 480 + 90 * (piece.length % 4));
  };
  setTimeout(next, 900);
}

/** The microphone behind `?pill=recording`: phrases with pauses. `&mute` sends nothing, `&loud` is one long shout. */
export function playTake(): void {
  if (query.has("backdrop")) document.body.style.background = query.get("backdrop") === "light" ? "#e6ebee" : "#14181b";
  Object.assign(window, { pillEvent: (name: PillName) => events.pillEvent.emit(pillFixture(name)) });
  if (query.get("pill")?.startsWith("recording-live")) playWords();
  const quiet = query.get("pill") === "recording-quiet";
  let i = 60;
  if (!query.has("mute"))
    setInterval(() => {
      i++;
      const phrase = i % 80 < 62 ? 0.12 + 0.1 * Math.sin(i / 5) + 0.06 * Math.sin(i / 1.7) : 0.004;
      void events.levelEvent.emit({ rms: quiet ? 0.0005 : query.has("loud") ? 0.5 : phrase });
    }, 33);
}
