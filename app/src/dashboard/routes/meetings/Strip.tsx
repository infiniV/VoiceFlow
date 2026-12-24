import { useEffect, useMemo, useRef } from "react";
import { createLoop, createMeter, createRibbon, createVoice, reducedMotion } from "@/lib/aurora";
import type { Look, Picture } from "@/lib/aurora";
import type { MeetingSegment } from "@/lib/bindings";
import { useSettings } from "@/dashboard/settings";

const SCALE = 0.6;
const RATE = 20;
/** Loudness travels this many pixels a second, and swells over this share of the width. */
const SPEED = 60;
const SMOOTH = 0.05;

const base = { cy: 0.66, lit: 1, crest: 0.75, fade: [0.15, 0.15], calm: 0 } as const;
const LIVE: Look = { ...base, slope: 0.02, thin: 0.12, wide: 0.4, wave: 0.07, bend: 0.5, seed: 1.2 };
const WHOLE: Look = { ...base, slope: 0.01, thin: 0.14, wide: 0.42, wave: 0.06, bend: 0.4, seed: 1.2 };
/** The other side is another stretch of the ribbon, hung upside down below the first. */
const OTHER_SEED = 3;

function put(canvas: HTMLCanvasElement, { width, height, data }: Picture) {
  canvas.width = width;
  canvas.height = height;
  canvas.getContext("2d")?.putImageData(new ImageData(data, width, height), 0, 0);
}

type Side = { flip?: boolean };

/** One side of a call while it is recorded: its loudness, as light. Says nothing in words; the page does. */
export function LiveStrip({ level, flip }: Side & { level: number }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const { theme } = useSettings();
  const now = useRef(level);
  const wake = useRef(() => {});

  useEffect(() => {
    const el = canvas.current!;
    let ribbon: ReturnType<typeof createRibbon> | null = null;
    let voice: ReturnType<typeof createVoice> | null = null;
    let stood = -1;
    const hear = createMeter();
    const paint = () => ribbon && voice && put(el, ribbon.paint(voice.t, voice.loudness()));
    const loop = createLoop(RATE, (dt) => {
      if (!voice || reducedMotion()) return false;
      const loud = now.current > 0 ? hear(now.current) : 0;
      voice.step(dt, loud);
      paint();
      return now.current > 0 || !voice.settled(0);
    });
    /** With reduced motion the light only changes between silence and a voice. It never travels. */
    const stand = () => {
      const loud = now.current > 0.004 ? 0.7 : 0;
      if (!ribbon || loud === stood) return;
      stood = loud;
      put(el, ribbon.paint(0, new Float32Array(ribbon.width).fill(loud)));
    };
    const fit = () => {
      if (!el.clientWidth) return;
      ribbon = createRibbon({ ...LIVE, seed: flip ? OTHER_SEED : LIVE.seed }, theme, el.clientWidth, el.clientHeight, SCALE);
      voice = createVoice(ribbon.width, SCALE, SPEED, SMOOTH, 0);
      stood = -1;
      if (reducedMotion()) stand();
      else paint();
    };
    const sizes = new ResizeObserver(fit);
    sizes.observe(el);
    wake.current = () => (reducedMotion() ? stand() : now.current > 0 && loop.start());
    return () => {
      wake.current = () => {};
      loop.stop();
      sizes.disconnect();
    };
  }, [theme, flip]);

  useEffect(() => {
    now.current = level;
    wake.current();
  }, [level]);

  return <canvas ref={canvas} aria-hidden="true" className={`strip-live${flip ? " flip" : ""}`} />;
}

/** How much of each of `width` equal pieces of a recording somebody talks in, 0 to 1, swelling softly at the ends. */
export function talk(segments: Pick<MeetingSegment, "start_ms" | "end_ms">[], ms: number, width: number): Float32Array<ArrayBuffer> {
  let loud = new Float32Array(width);
  const piece = Math.max(1, ms) / width;
  for (const { start_ms, end_ms } of segments) {
    for (let x = Math.max(0, Math.floor(start_ms / piece)); x < width && x * piece < end_ms; x++) {
      loud[x] = Math.min(1, loud[x] + (Math.min(end_ms, (x + 1) * piece) - Math.max(start_ms, x * piece)) / piece);
    }
  }
  const reach = Math.max(1, Math.round(width * 0.012));
  for (let pass = 0; pass < 3; pass++) {
    const next = new Float32Array(width);
    for (let x = 0; x < width; x++) {
      let sum = 0;
      for (let i = -reach; i <= reach; i++) sum += loud[Math.min(width - 1, Math.max(0, x + i))];
      next[x] = sum / (2 * reach + 1);
    }
    loud = next;
  }
  return loud;
}

/** A whole recording as light: one side wide where that side talks, and thin where it is silent. It stands still. */
export function WholeStrip({ segments, ms, flip }: Side & { segments: MeetingSegment[]; ms: number }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const { theme } = useSettings();
  const shape = useMemo(() => (width: number) => talk(segments, ms, width), [segments, ms]);
  useEffect(() => {
    const el = canvas.current!;
    const sizes = new ResizeObserver(() => {
      if (!el.clientWidth) return;
      const ribbon = createRibbon({ ...WHOLE, seed: flip ? OTHER_SEED : WHOLE.seed }, theme, el.clientWidth, el.clientHeight, SCALE);
      put(el, ribbon.paint(0, shape(ribbon.width)));
    });
    sizes.observe(el);
    return () => sizes.disconnect();
  }, [theme, flip, shape]);
  return <canvas ref={canvas} aria-hidden="true" className={`strip-whole${flip ? " flip" : ""}`} />;
}
