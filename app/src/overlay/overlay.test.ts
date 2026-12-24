import { beforeEach, describe, expect, it, vi } from "vitest";
import { barHeights, createOverlay, levelToAmp, modelLabel } from "./view";

describe("overlay view", () => {
  let root: HTMLElement;
  beforeEach(() => {
    vi.useFakeTimers();
    document.body.innerHTML = '<div id="root"></div>';
    root = document.getElementById("root")!;
  });

  it("shows a recording pill with meter and partial text", () => {
    const o = createOverlay(root);
    o.setModel("parakeet-tdt-0.6b-v3");
    o.phase({ Recording: { s: 1, mode: "Hold", since_ms: 0 } });
    o.level(0.2);
    o.partial("hello there");
    expect(o.state()).toBe("recording");
    expect(root.querySelector(".pill")!.getAttribute("data-state")).toBe("recording");
    expect(root.querySelector(".label")!.textContent).toBe("pa·v3");
    expect(root.querySelector(".text")!.textContent).toBe("hello there");
    expect(root.querySelector("canvas.meter")).not.toBeNull();
  });

  it("goes busy on transcribing and keeps the partial text", () => {
    const o = createOverlay(root);
    o.phase({ Recording: { s: 1, mode: "Hold", since_ms: 0 } });
    o.partial("first segment");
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

  it("shows Failed with the message and survives a following Idle", () => {
    const o = createOverlay(root);
    o.phase({ Failed: { message: "Microphone unavailable" } });
    o.phase("Idle");
    expect(o.state()).toBe("failed");
    expect(root.querySelector(".text")!.textContent).toBe("Microphone unavailable");
    vi.advanceTimersByTime(4000);
    expect(o.state()).toBe("hidden");
  });

  it("maps levels to v1 bar heights", () => {
    expect(barHeights(0)).toEqual([3, 3, 3, 3, 3]);
    expect(barHeights(1)[2]).toBe(14);
    expect(levelToAmp(null)).toBe(0);
    expect(levelToAmp(4)).toBe(1);
    expect(modelLabel("whisper-large-v3-turbo")).toBe("wh·turbo");
  });
});
