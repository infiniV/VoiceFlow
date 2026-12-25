import { createLoop, createMeter, createRibbon, createVoice } from "@/lib/aurora";
import type { Look } from "@/lib/aurora";

/** The part of the pill the light may fill, in CSS pixels. The pill grows past it to make room for words. */
export const LIGHT = { width: 176, height: 40 };
const SCALE = 1.25;
const RATE = 30;
const SPEED = 44;
const SMOOTH = 0.06;
/** How loud the still picture for reduced motion is. */
const STILL = 0.6;
/** Levels come 30 times a second while the microphone is open. This long without one is silence. */
const LOST_MS = 300;

const LOOK: Look = { slope: 0.06, cy: 0.6, thin: 0.26, wide: 0.5, wave: 0.13, bend: 0.62, seed: 5.6, lit: 1, crest: 0.75, fade: [0.2, 0.2], calm: 0 };

export type Light = {
  /** Lights up for a take. With `still` it is one picture that never moves. */
  start: (still: boolean) => void;
  stop: () => void;
  /** The loudness of the microphone (RMS). */
  level: (rms: number) => void;
  /** True while a frame is due. */
  running: () => boolean;
};

/** The aurora inside the pill: the user's voice, entering on the left. `each` moves what else moves, in the same frames. */
export function createLight(canvas: HTMLCanvasElement, each: (dt: number) => void): Light {
  const ribbon = createRibbon(LOOK, "dark", LIGHT.width, LIGHT.height, SCALE);
  canvas.width = ribbon.width;
  canvas.height = ribbon.height;
  const fresh = (level: number) => createVoice(ribbon.width, SCALE, SPEED, SMOOTH, level);
  let voice = fresh(0);
  let hear = createMeter();
  let level = 0;
  let heardAt = 0;

  const paint = () => {
    const { width, height, data } = ribbon.paint(voice.t, voice.loudness());
    canvas.getContext("2d")?.putImageData(new ImageData(data, width, height), 0, 0);
  };
  const loop = createLoop(RATE, (dt) => {
    if (performance.now() - heardAt > LOST_MS) level = 0;
    voice.step(dt, level);
    paint();
    each(dt);
    return true;
  });
  let on = false;
  // The loop ends when the page goes out of sight, and a take may still be running when it comes back.
  document.addEventListener("visibilitychange", () => on && loop.start());

  return {
    start(still) {
      voice = fresh(still ? STILL : 0);
      hear = createMeter();
      level = 0;
      on = !still;
      paint();
      if (on) loop.start();
    },
    stop() {
      on = false;
      loop.stop();
    },
    level(rms) {
      level = hear(rms);
      heardAt = performance.now();
    },
    running: loop.running,
  };
}
