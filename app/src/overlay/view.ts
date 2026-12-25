import type { PillEvent } from "@/lib/bindings";
import { clock, keyLabel } from "@/lib/format";
import type { Chord, Kept, PasteChord } from "@/lib/bindings";
import { createLight } from "./light";
import { createWords, STAY_MS } from "./words";
import type { LiveWords } from "./words";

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
  /** More words of the take that is being recorded. */
  words: (text: string) => void;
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
  /** The words of this take, once there are any. */
  let said: LiveWords | undefined;
  const light = createLight(canvas, (dt) => said?.step(dt));

  let state: PillState = "hidden";
  let calm = false;
  /** When the newest words came. */
  let newest = 0;
  let addWords: ((text: string) => void) | undefined;
  let second: ReturnType<typeof setTimeout> | undefined;
  let leaving: ReturnType<typeof setTimeout> | undefined;

  const forget = () => {
    said?.clear();
    said = addWords = undefined;
    pill.dataset.live = "false";
  };

  const set = (next: PillState, name: string, ...content: (Node | string)[]) => {
    clearTimeout(second);
    clearTimeout(leaving);
    if (next !== "recording") {
      light.stop();
      forget();
    }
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
    forget();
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

  const recording = (r: { elapsed_ms: number; latched: boolean; quiet: boolean; finish: Chord }) => {
    const began = performance.now() - r.elapsed_ms;
    if (state !== "recording") light.start(calm);
    const time = el("span", "num");
    const parts: Line = r.quiet ? ["Still listening"] : r.latched && r.finish.length ? ["Tap ", keys(r.finish), " to finish"] : [];
    const hint = parts.length ? el("span", "hint", ...line(parts)) : undefined;
    set("recording", "Recording", ...(said ? [said.element] : []), time, ...(hint ? [hint] : []));
    const tick = () => {
      clearTimeout(second);
      const now = performance.now();
      const ms = now - began;
      const idle = now - newest;
      // While words come, they have the place of the hint.
      const flowing = !!said && idle < STAY_MS;
      if (said && !flowing) {
        if (idle < STAY_MS + 1000) said.leave();
        else said.clear();
      }
      if (hint) hint.hidden = flowing;
      const timed = (!!hint && !flowing) || ms >= TIME_AFTER_MS;
      pill.dataset.words = String(timed || !!said);
      time.textContent = timed ? clock(ms).replace(/^0/, "") : "";
      second = setTimeout(tick, 1000 - (ms % 1000));
    };
    addWords = (text) => {
      if (!said) {
        said = createWords(calm);
        body.prepend(said.element);
        // The pill makes room once, and keeps it until the take ends.
        pill.dataset.live = "true";
      }
      newest = performance.now();
      tick();
      said.add(text);
    };
    tick();
  };

  return {
    state: () => state,
    animating: light.running,
    level: (rms) => {
      if (state === "recording") light.level(rms ?? 0);
    },
    words: (text) => addWords?.(text),
    show({ pill: p, still }) {
      document.documentElement.classList.toggle("reduced-motion", still);
      calm = still || (window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false);
      if (p === "Hidden") return leave(calm);
      if (p === "Writing") return set("writing", "Writing it down", el("i", "line"));
      if (p === "Sent") return set("sent", "Done", el("i", "glow"), el("i", "tick"));
      if (p === "NothingHeard") return set("nothing", "", el("i", "flat"), "Nothing heard");
      if (p === "NoMic") return set("no-mic", "", ...card("No microphone found"));
      if (p.OtherMic) return set("other-mic", "", ...card(`Using ${p.OtherMic.using}`, "Your headset keeps its music quality."));
      if (p.Recording) return recording(p.Recording);
      if (p.Copied) return set("not-pasted", "", ...card(p.Copied.failed ? "Couldn't paste here" : "It's copied", p.Copied.failed ? "It's copied. Press " : "Press ", PASTE[p.Copied.press]));
      if (p.Rest) return set("not-pasted", "", ...card("Only part was pasted", "Go back and press ", PASTE[p.Rest.press], " for the rest"));
      if (p.Kept) return set("kept", "", ...card(STOPPED[p.Kept.why], "The text is in history."));
      if (p.Silent) return set("silent", "", ...card(`No sound from ${p.Silent.mic ?? "the microphone"}`, "Is it muted?"));
      if (p.NoText) {
        const { voice, kept, retry } = p.NoText;
        const says = voice ? "Heard you, but no words" : "No text came back";
        if (!kept) return set("no-text", "", ...card(says, "It wasn't kept. Say it again."));
        return set("no-text", "", ...card(says, ...(retry ? ["It's kept. ", keys(retry), " to try again"] : ["It's kept in VoiceFlow."])));
      }
    },
  };
}
