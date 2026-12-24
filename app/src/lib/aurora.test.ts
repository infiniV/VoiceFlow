import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createMeter, createVoice, mountAurora, renderAurora } from "./aurora";
import type { Picture, Scene } from "./aurora";
import { events, mockCommands } from "./bindings";

const same = (a: Picture, b: Picture) => a.data.every((v, i) => v === b.data[i]);
/** All the light in a picture, and how many pixels have some. */
const light = (p: Picture) => p.data.reduce((n, v, i) => (i % 4 === 3 ? n + v : n), 0);
const area = (p: Picture) => p.data.reduce((n, v, i) => (i % 4 === 3 && v > 40 ? n + 1 : n), 0);

describe("the ribbon", () => {
  it("draws the same frame for the same time and loudness, and another for others", () => {
    const at = { t: 7.3, level: 0.4 };
    const frame = renderAurora("dictation", "dark", 700, 290, at);
    expect(same(frame, renderAurora("dictation", "dark", 700, 290, at))).toBe(true);
    expect(same(frame, renderAurora("dictation", "dark", 700, 290, { ...at, t: 9 }))).toBe(false);
    expect(same(frame, renderAurora("dictation", "dark", 700, 290, { ...at, level: 0.8 }))).toBe(false);
  });

  it("gets wider and brighter with loudness, step by step", () => {
    const at = [0, 0.25, 0.5, 0.75, 1].map((level) => renderAurora("onboarding", "dark", 700, 460, { level }));
    for (let i = 1; i < at.length; i++) {
      expect(light(at[i])).toBeGreaterThan(light(at[i - 1]));
      expect(area(at[i])).toBeGreaterThan(area(at[i - 1]));
    }
  });

  it("swells: neighbours along the ribbon never differ like bars, however wild the voice", () => {
    const voice = createVoice(220, 1.25, 44, 0.06, 0);
    let widest = 0;
    for (let i = 0; i < 400; i++) {
      voice.step(1 / 30, i % 6 < 3 ? 1 : 0);
      const loud = voice.loudness();
      for (let x = 1; x < loud.length; x++) widest = Math.max(widest, Math.abs(loud[x] - loud[x - 1]));
    }
    expect(widest).toBeLessThan(0.03);
  });

  it("hears a quiet microphone, and silence as silence", () => {
    const run = (rms: number) => {
      const hear = createMeter();
      let v = 0;
      for (let i = 0; i < 600; i++) v = hear(i % 30 < 20 ? rms : rms / 50);
      for (let i = 0; i < 10; i++) v = hear(rms);
      return v;
    };
    expect(run(0.01)).toBeGreaterThan(0.6);
    expect(run(0.3)).toBeGreaterThan(0.6);
    expect(run(0)).toBe(0);
  });
});

describe("the light on a page", () => {
  let frames: Uint8ClampedArray[];
  let hidden = false;
  let calm = false;
  let fit = () => {};
  const speak = async (n: number) => {
    for (let i = 0; i < n; i++) {
      await events.levelEvent.emit({ rms: 0.3 });
      await vi.advanceTimersByTimeAsync(33);
    }
  };
  const mount = async (scene: Scene) => {
    const canvas = document.createElement("canvas");
    Object.defineProperties(canvas, { clientWidth: { value: 300 }, clientHeight: { value: 200 } });
    const stop = mountAurora(canvas, scene, "dark");
    fit();
    await vi.advanceTimersByTimeAsync(50);
    return stop;
  };

  beforeEach(() => {
    vi.useFakeTimers();
    frames = [];
    hidden = calm = false;
    mockCommands({});
    vi.stubGlobal("ImageData", class { constructor(public data: Uint8ClampedArray) {} });
    vi.stubGlobal("ResizeObserver", class { constructor(f: () => void) { fit = f; } observe() {} disconnect() {} });
    vi.stubGlobal("matchMedia", () => ({ matches: calm }));
    vi.spyOn(document, "visibilityState", "get").mockImplementation(() => (hidden ? "hidden" : "visible"));
    HTMLCanvasElement.prototype.getContext = (() => ({ putImageData: (i: ImageData) => frames.push(i.data.slice()) })) as never;
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("rests, moves with a voice, and comes to rest again", async () => {
    const stop = await mount("dictation");
    expect(frames).toHaveLength(1);
    expect([...frames[0]]).toEqual([...renderAurora("dictation", "dark", 300, 200).data]);
    await speak(30);
    expect(frames.length).toBeGreaterThan(20);
    await vi.advanceTimersByTimeAsync(20_000);
    const rested = frames.length;
    await vi.advanceTimersByTimeAsync(5_000);
    expect(frames).toHaveLength(rested);
    stop();
    await speak(5);
    expect(frames).toHaveLength(rested);
  });

  it("is one still frame with reduced motion", async () => {
    calm = true;
    await mount("dictation");
    await speak(30);
    expect(frames).toHaveLength(1);
  });

  it("never moves behind text", async () => {
    await mount("words");
    await mount("settings");
    await speak(30);
    expect(frames).toHaveLength(2);
  });

  it("draws nothing while the page is out of sight", async () => {
    await mount("dictation");
    await speak(10);
    hidden = true;
    await vi.advanceTimersByTimeAsync(50);
    const before = frames.length;
    await speak(30);
    expect(frames).toHaveLength(before);
  });
});
