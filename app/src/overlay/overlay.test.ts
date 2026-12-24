import { beforeEach, describe, expect, it, vi } from "vitest";
import { createOverlay, levelToAmp, modelLabel, strand, toneFor } from "./view";

describe("overlay view", () => {
  let root: HTMLElement;
  beforeEach(() => {
    vi.useFakeTimers();
    document.body.innerHTML = '<div id="root"></div>';
    root = document.getElementById("root")!;
  });

  it("shows a recording pill with the aurora and partial text", () => {
    const o = createOverlay(root);
    o.setModel("parakeet-tdt-0.6b-v3");
    o.phase({ Recording: { s: 1, mode: "Hold", since_ms: 0 } });
    o.level(0.2);
    o.partial(1, "hello there");
    expect(o.state()).toBe("recording");
    expect(root.querySelector(".pill")!.getAttribute("data-state")).toBe("recording");
    expect(root.querySelector(".label")!.textContent).toBe("pa·v3");
    expect(root.querySelector(".text")!.textContent).toBe("hello there");
    expect(root.querySelector("canvas.aurora")).not.toBeNull();
  });

  it("keeps the text when a tap latches, and clears it for a new take", () => {
    const o = createOverlay(root);
    o.phase({ Recording: { s: 1, mode: "Hold", since_ms: 0 } });
    o.partial(1, "first words");
    o.phase({ Recording: { s: 1, mode: "Toggle", since_ms: 0 } });
    expect(root.querySelector(".text")!.textContent).toBe("first words");
    o.phase({ Recording: { s: 2, mode: "Hold", since_ms: 0 } });
    expect(root.querySelector(".text")!.textContent).toBe("");
  });

  it("goes busy on transcribing and keeps the partial text", () => {
    const o = createOverlay(root);
    o.phase({ Recording: { s: 1, mode: "Hold", since_ms: 0 } });
    o.partial(1, "first segment");
    o.phase({ Transcribing: { s: 1 } });
    expect(o.state()).toBe("busy");
    expect(root.querySelector(".text")!.textContent).toBe("first segment");
  });

  it("shows Copied with a paste hint, then hides", () => {
    const o = createOverlay(root);
    o.delivered({ text: "x", delivery: { Copied: { reason: "no field" } } });
    expect(o.state()).toBe("copied");
    expect(root.querySelector(".text")!.textContent).toBe("Copied");
    expect(root.querySelector(".hint")!.textContent).toBe("Ctrl+V to paste");
    vi.advanceTimersByTime(4000);
    expect(o.state()).toBe("hidden");
  });

  it("stays with the take that is recording while the last one ends", () => {
    const o = createOverlay(root);
    const text = () => root.querySelector(".text")!.textContent;
    o.phase({ Recording: { s: 1, mode: "Hold", since_ms: 0 } });
    o.partial(1, "first take");
    o.phase({ Transcribing: { s: 1 } });
    o.phase({ Recording: { s: 2, mode: "Hold", since_ms: 0 } });
    o.partial(2, "second take");
    o.partial(1, "first take, longer");
    o.delivered({ text: "x", delivery: { Copied: { reason: "no field" } } });
    o.notice("Nothing heard");
    expect([o.state(), text()]).toEqual(["recording", "second take"]);
    o.phase({ Delivering: { s: 1 } });
    expect([o.state(), text()]).toEqual(["busy", "Pasting"]);
    o.phase({ Transcribing: { s: 2 } });
    expect(text()).toBe("second take");
  });

  it("shows why nothing was pasted and survives a following Idle", () => {
    const o = createOverlay(root);
    o.phase({ Starting: { s: 1 } });
    o.notice(null);
    expect([o.state(), root.querySelector(".text")!.textContent]).toEqual(["busy", "Starting"]);
    o.notice("Microphone unavailable");
    o.phase("Idle");
    expect(o.state()).toBe("failed");
    expect(root.querySelector(".text")!.textContent).toBe("Microphone unavailable");
    vi.advanceTimersByTime(4000);
    expect(o.state()).toBe("hidden");
  });

  it("colours the aurora by phase: red, blue, green", () => {
    expect(toneFor({ Recording: { s: 1, mode: "Hold", since_ms: 0 } })).toBe("rec");
    expect(toneFor({ Transcribing: { s: 1 } })).toBe("busy");
    expect(toneFor({ Cleaning: { s: 1, text: "x" } })).toBe("busy");
    expect(toneFor({ Delivering: { s: 1 } })).toBe("done");
    expect(toneFor({ Starting: { s: 1 } })).toBe("busy");
    expect(toneFor("Idle")).toBeNull();
    const o = createOverlay(root);
    o.phase({ Recording: { s: 1, mode: "Hold", since_ms: 0 } });
    expect(root.querySelector(".pill")!.getAttribute("data-tone")).toBe("rec");
    o.phase({ Transcribing: { s: 1 } });
    o.delivered({ text: "x", delivery: { Pasted: { method: "VirtualKeyboard" } } });
    expect(o.tone()).toBe("done");
  });

  it("animates only while shown and active, and stops once hidden", () => {
    const o = createOverlay(root);
    expect(o.animating()).toBe(false);
    o.phase({ Recording: { s: 1, mode: "Hold", since_ms: 0 } });
    expect(o.animating()).toBe(true);
    o.phase("Idle");
    vi.advanceTimersByTime(2000);
    expect(o.state()).toBe("hidden");
    expect(o.animating()).toBe(false);
  });

  it("draws no animation frames with reduced motion", () => {
    const o = createOverlay(root);
    o.setReduced(true);
    o.phase({ Recording: { s: 1, mode: "Hold", since_ms: 0 } });
    o.level(0.2);
    vi.advanceTimersByTime(500);
    expect(o.state()).toBe("recording");
    expect(o.animating()).toBe(false);
  });

  it("tapers the ribbon to its ends and widens it with the voice", () => {
    const quiet = strand(0, 1, 0);
    const loud = strand(0, 1, 1);
    expect(quiet[0]).toBeCloseTo(0);
    expect(loud[loud.length - 1]).toBeCloseTo(0);
    const span = (ys: number[]) => Math.max(...ys.map(Math.abs));
    expect(span(loud)).toBeGreaterThan(span(quiet) * 2);
    expect(span(loud)).toBeLessThanOrEqual(8);
  });

  it("maps levels to amplitude and model ids to labels", () => {
    expect(levelToAmp(null)).toBe(0);
    expect(levelToAmp(4)).toBe(1);
    expect(modelLabel("whisper-large-v3-turbo")).toBe("wh·turbo");
  });
});
