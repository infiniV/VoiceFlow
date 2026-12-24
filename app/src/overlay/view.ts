import type { PillEvent } from "@/lib/bindings";
import { clock, keyLabel } from "@/lib/format";
import type { Chord, Kept, PasteChord } from "@/lib/bindings";
import { createLight } from "./light";

/** What the pill shows, as the page names it: `data-state` in the CSS and in scripts/pill-check.mjs. */
export type PillState = "hidden" | "recording" | "writing" | "sent" | "not-pasted" | "no-text" | "kept" | "silent" | "nothing" | "no-mic" | "other-mic";

/** A take shorter than this shows no time: it would only be a thing to watch. */
const TIME_AFTER_MS = 20_000;
const LEAVE_MS = 220;

const PASTE: Record<PasteChord, string[]> = {
  Auto: ["Ctrl", "V"],
  CtrlV: ["Ctrl", "V"],
  CtrlShiftV: ["Ctrl", "Shift", "V"],
  ShiftInsert: ["Shift", "Insert"],
  CmdV: ["⌘", "V"],
};

const STOPPED: Record<Kept, string> = {
  Quiet: "Stopped after a long silence",
  TimeLimit: "Stopped after 30 minutes",
  MicLost: "The microphone went away",
  DiskError: "Couldn't save more audio",
  Restart: "Recovered a dictation",
  Retry: "Written on the second try",
};

const el = (tag: string, className: string, ...children: (Node | string)[]) => {
  const e = document.createElement(tag);
  if (className) e.className = className;
  e.append(...children);
  return e;
};
/** Words and keys in one line: ["Tap ", ["F9"], " to finish"]. */
type Line = (string | string[])[];
const line = (parts: Line) => parts.flatMap((p) => (typeof p === "string" ? [p] : p.flatMap((key, i) => [i ? " " : "", el("kbd", "", key)])));
const keys = (chord: Chord) => chord.map(keyLabel);
const card = (title: string, ...rest: Line) => [el("i", "glow"), el("span", "words", el("b", "", title), el("span", "", ...line(rest)))];

export type Overlay = {
  show: (p: PillEvent) => void;
  level: (rms: number | null) => void;
  state: () => PillState;
  /** True while the light is due another frame. */
  animating: () => boolean;
};

export function createOverlay(root: HTMLElement): Overlay {
  const canvas = el("canvas", "light") as HTMLCanvasElement;
  canvas.setAttribute("aria-hidden", "true");
  const body = el("div", "body");
  const pill = el("div", "pill", canvas, body);
  pill.setAttribute("role", "status");
  pill.dataset.state = "hidden";
  root.replaceChildren(pill);
  const light = createLight(canvas);

  let state: PillState = "hidden";
  let second: ReturnType<typeof setTimeout> | undefined;
  let leaving: ReturnType<typeof setTimeout> | undefined;

  const set = (next: PillState, name: string, ...content: (Node | string)[]) => {
    clearTimeout(second);
    clearTimeout(leaving);
    if (next !== "recording") light.stop();
    state = next;
    pill.dataset.state = next;
    pill.dataset.leaving = "false";
    // States with no words still have a name for a screen reader.
    if (name) pill.setAttribute("aria-label", name);
    else pill.removeAttribute("aria-label");
    body.replaceChildren(...content);
    // One frame at the start position first, so it can move in.
    if (pill.dataset.shown !== "true") requestAnimationFrame(() => state !== "hidden" && (pill.dataset.shown = "true"));
  };

  const leave = (still: boolean) => {
    if (state === "hidden") return;
    clearTimeout(second);
    light.stop();
    state = "hidden";
    pill.dataset.leaving = "true";
    leaving = setTimeout(
      () => {
        pill.dataset.state = "hidden";
        pill.dataset.shown = "false";
        pill.dataset.leaving = "false";
        body.replaceChildren();
      },
      still ? 0 : LEAVE_MS,
    );
  };

  const recording = (r: { elapsed_ms: number; latched: boolean; quiet: boolean; finish: Chord }, still: boolean) => {
    const began = performance.now() - r.elapsed_ms;
    if (state !== "recording") light.start(still);
    const time = el("span", "num");
    const hint: Line = r.quiet ? ["Still listening"] : r.latched && r.finish.length ? ["Tap ", keys(r.finish), " to finish"] : [];
    set("recording", "Recording", time, ...(hint.length ? [el("span", "", ...line(hint))] : []));
    const tick = () => {
      const ms = performance.now() - began;
      const show = hint.length > 0 || ms >= TIME_AFTER_MS;
      pill.dataset.words = String(show);
      time.textContent = show ? clock(ms).replace(/^0/, "") : "";
      second = setTimeout(tick, 1000 - (ms % 1000));
    };
    tick();
  };

  return {
    state: () => state,
    animating: light.running,
    level: (rms) => {
      if (state === "recording") light.level(rms ?? 0);
    },
    show({ pill: p, still }) {
      document.documentElement.classList.toggle("reduced-motion", still);
      const calm = still || (window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false);
      if (p === "Hidden") return leave(calm);
      if (p === "Writing") return set("writing", "Writing it down", el("i", "line"));
      if (p === "Sent") return set("sent", "Done", el("i", "glow"), el("i", "tick"));
      if (p === "NothingHeard") return set("nothing", "", el("i", "flat"), "Nothing heard");
      if (p === "NoMic") return set("no-mic", "", ...card("No microphone found"));
      if (p.OtherMic) return set("other-mic", "", ...card(`Using ${p.OtherMic.using}`, "Your headset keeps its music quality."));
      if (p.Recording) return recording(p.Recording, calm);
      if (p.Copied) return set("not-pasted", "", ...card(p.Copied.failed ? "Couldn't paste here" : "It's copied", p.Copied.failed ? "It's copied. Press " : "Press ", PASTE[p.Copied.press]));
      if (p.Rest) return set("not-pasted", "", ...card("Only part was pasted", "Go back and press ", PASTE[p.Rest.press], " for the rest"));
      if (p.Kept) return set("kept", "", ...card(STOPPED[p.Kept.why], "The text is in history."));
      if (p.Silent) return set("silent", "", ...card(`No sound from ${p.Silent.mic ?? "the microphone"}`, "Is it muted?"));
      if (p.NoText) {
        const { kept, retry } = p.NoText;
        if (!kept) return set("no-text", "", ...card("No text came back", "It wasn't kept. Say it again."));
        return set("no-text", "", ...card("No text came back", ...(retry ? ["It's kept. ", keys(retry), " to try again"] : ["It's kept in VoiceFlow."])));
      }
    },
  };
}
