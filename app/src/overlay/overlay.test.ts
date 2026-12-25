import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { events, mockCommands } from "@/lib/bindings";
import type { Pill_Serialize as Pill, PillEvent_Serialize as PillEvent } from "@/lib/bindings";
import { PILLS } from "@/mock/pill";
import { connect } from "./connect";
import { createOverlay } from "./view";

const pill = () => document.querySelector<HTMLElement>(".pill")!;
const said = () => pill().textContent!.replace(/\s+/g, " ").trim();
const take = PILLS.recording.Recording;
const ev = (p: Pill, still = false): PillEvent => ({ pill: p, still });

let root: HTMLElement;
beforeEach(() => {
  document.body.innerHTML = '<div id="root"></div>';
  root = document.getElementById("root")!;
  // jsdom has no canvas; pill-check.mjs looks at the pixels.
  HTMLCanvasElement.prototype.getContext = () => null;
});

describe("what the pill says", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  it("shows the time after 20 seconds, and keeps counting", () => {
    const o = createOverlay(root);
    o.show(ev({ Recording: { ...take, elapsed_ms: 18_500 } }));
    expect(said()).toBe("");
    vi.advanceTimersByTime(1_600);
    expect(said()).toBe("0:20");
    vi.advanceTimersByTime(64_000);
    expect(said()).toBe("1:24");
  });

  it("names the key as soon as a tap keeps it listening, without starting the light again", () => {
    const o = createOverlay(root);
    o.show(ev({ Recording: take }));
    const canvas = pill().querySelector("canvas");
    o.show(ev({ Recording: { ...take, latched: true, finish: ["Ctrl", "Super"] } }));
    expect(said()).toBe("0:03Tap Ctrl Super to finish");
    expect([...pill().querySelectorAll("kbd")].map((k) => k.textContent)).toEqual(["Ctrl", "Super"]);
    expect(pill().querySelector("canvas")).toBe(canvas);
  });

  it("does not claim a take is kept, or that a paste failed, when it isn't so", () => {
    const o = createOverlay(root);
    o.show(ev({ NoText: { voice: false, kept: false, retry: null } }));
    expect(said()).toBe("No text came backIt wasn't kept. Say it again.");
    o.show(ev({ NoText: { voice: false, kept: true, retry: null } }));
    expect(said()).toBe("No text came backIt's kept in VoiceFlow.");
    o.show(ev({ NoText: { voice: true, kept: true, retry: null } }));
    expect(said()).toBe("Heard you, but no wordsIt's kept in VoiceFlow.");
    o.show(ev({ Copied: { press: "CmdV", failed: false } }));
    expect(said()).toBe("It's copiedPress ⌘ V");
    o.show(ev({ Copied: { press: "CtrlShiftV", failed: true } }));
    expect(said()).toBe("Couldn't paste hereIt's copied. Press Ctrl Shift V");
    o.show(ev({ Rest: { press: "CtrlShiftV" } }));
    expect(said()).toBe("Only part was pastedGo back and press Ctrl Shift V for the rest");
    o.show(ev({ Silent: { mic: null } }));
    expect(said()).toBe("No sound from the microphoneIs it muted?");
  });

  it("gives every state without words a name for a screen reader", () => {
    const o = createOverlay(root);
    for (const [name, p] of Object.entries(PILLS)) {
      if (p === "Hidden") continue;
      o.show(ev(p));
      expect(said() || pill().getAttribute("aria-label"), name).toBeTruthy();
    }
  });

  it("puts a microphone's name in as text", () => {
    const o = createOverlay(root);
    o.show(ev({ Silent: { mic: "<img src=x>" } }));
    expect(pill().querySelector("img")).toBeNull();
    expect(said()).toContain("<img src=x>");
  });

  it("leaves nothing running once hidden, even when hidden while recording", () => {
    const o = createOverlay(root);
    o.show(ev({ Recording: take }));
    expect(o.animating()).toBe(true);
    o.show(ev("Hidden"));
    expect([o.state(), o.animating()]).toEqual(["hidden", false]);
    vi.advanceTimersByTime(300);
    expect(pill().dataset.state).toBe("hidden");
    expect(vi.getTimerCount()).toBe(0);
  });

  it("a new take during the fade out is shown", () => {
    const o = createOverlay(root);
    o.show(ev("Sent"));
    vi.advanceTimersByTime(50);
    o.show(ev("Hidden"));
    vi.advanceTimersByTime(100);
    o.show(ev({ Recording: take }));
    vi.advanceTimersByTime(1_000);
    expect([pill().dataset.state, pill().dataset.shown, pill().dataset.leaving]).toEqual(["recording", "true", "false"]);
  });

  it("does not move with the app's own reduced motion", () => {
    const o = createOverlay(root);
    o.show(ev({ Recording: take }, true));
    o.level(0.3);
    vi.advanceTimersByTime(500);
    expect([o.state(), o.animating()]).toEqual(["recording", false]);
    expect(document.documentElement.classList.contains("reduced-motion")).toBe(true);
    o.show(ev("Hidden"));
    expect(document.documentElement.classList.contains("reduced-motion")).toBe(false);
  });
});

describe("the words while the user talks", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());
  const line = () => pill().querySelector<HTMLElement>(".said");

  it("come one after another, and are not read aloud", () => {
    const o = createOverlay(root);
    o.show(ev({ Recording: take }));
    expect(line()).toBeNull();
    o.words(" Water the");
    o.words(" beans.");
    expect(said()).toBe("Water the beans.");
    expect(line()!.getAttribute("aria-hidden")).toBe("true");
  });

  it("are gone with the take, however it ends, and none comes after it", () => {
    for (const [name, end] of Object.entries(PILLS)) {
      if (typeof end === "object" && "Recording" in end) continue;
      const o = createOverlay(root);
      o.show(ev({ Recording: take }));
      o.words(" Water the beans.");
      o.show(ev(end));
      expect(pill().textContent, name).not.toContain("beans");
      o.words(" beans");
      expect(pill().textContent, name).not.toContain("beans");
      o.show(ev({ Recording: take }));
      expect(said(), name).toBe("");
    }
  });

  it("take the place of the key to press, which is back when they stop", () => {
    const o = createOverlay(root);
    o.show(ev({ Recording: take }));
    o.words(" Water the beans.");
    o.show(ev({ Recording: { ...take, latched: true } }));
    const hint = () => pill().querySelector<HTMLElement>(".hint")!;
    expect(said()).toContain("Water the beans.");
    expect(hint().hidden).toBe(true);
    vi.advanceTimersByTime(5_000);
    expect([hint().hidden, line()!.dataset.leaving]).toEqual([false, "true"]);
    vi.advanceTimersByTime(1_000);
    expect(line()!.textContent).toBe("");
    o.words(" And the peas.");
    expect([hint().hidden, line()!.textContent]).toEqual([true, "And the peas."]);
  });

  it("keeps no more of them than the line can show", () => {
    const o = createOverlay(root);
    o.show(ev({ Recording: take }));
    for (let i = 0; i < 200; i++) o.words(` word${i}`);
    expect(line()!.textContent!.length).toBeLessThan(120);
    expect(line()!.textContent!.endsWith(" word199")).toBe(true);
  });
});

describe("a page that loads late", () => {
  it("shows the take that is already running", async () => {
    mockCommands({ pillState: () => ev(PILLS["recording-long"]) });
    const o = createOverlay(root);
    await connect(o);
    expect(o.state()).toBe("recording");
    expect(said()).toBe("1:24");
  });

  it("believes an event over an answer that was already on its way", async () => {
    let answer: ((e: PillEvent) => void) | undefined;
    mockCommands({ pillState: () => new Promise<PillEvent>((r) => (answer = r)) });
    const o = createOverlay(root);
    const connected = connect(o);
    await vi.waitFor(() => expect(answer).toBeDefined());
    await events.pillEvent.emit(ev("Writing"));
    expect(o.state()).toBe("writing");
    answer!(ev({ Recording: take }));
    await connected;
    expect(o.state()).toBe("writing");
  });

  it("asks again when the page comes back into sight", async () => {
    let now: Pill = "Hidden";
    mockCommands({ pillState: () => ev(now) });
    const o = createOverlay(root);
    await connect(o);
    now = "NoMic";
    document.dispatchEvent(new Event("visibilitychange"));
    await vi.waitFor(() => expect(o.state()).toBe("no-mic"));
  });
});
