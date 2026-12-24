/**
 * The aurora: one wide, folded ribbon of light, from docs/v2/redo/sky/aurora.js, which the operator approved. Four
 * folds, green, teal, blue and violet, share one slow bend but drift on their own curves, so they part, meet and cross
 * like cloth. Each is a bright soft crest with a long glow above it. Small framebuffer, no library, no GPU.
 *
 * Pages reach it through `mountAurora`, the pill through `overlay/light.ts`. What has to stay true:
 *
 * 1. Loudness only widens and brightens the folds, smoothed over a long stretch. Never bars, rays or a waveform.
 * 2. Text stays readable. A scene that lies behind text is dim enough for 4.5:1 at every pixel, and one that runs under
 *    the header keeps that strip calm. contrast.test.ts reads the pixels of `renderAurora` to check both.
 * 3. A frame depends only on its time and loudness.
 */
import { events } from "@/lib/bindings";

export type Scene = "dictation" | "meetings" | "onboarding" | "words" | "settings";
export type Theme = "light" | "dark";

type Rgb = readonly [number, number, number];

/** The shape of a ribbon. Lengths are shares of its height, so it looks the same at any size. */
export type Look = {
  /** Height of the middle, and how far it climbs from the middle to an end. */
  cy: number;
  slope: number;
  /** Thickness in silence, and what the loudest voice adds. */
  thin: number;
  wide: number;
  wave: number;
  bend: number;
  /** Which stretch of the endless ribbon this is. */
  seed: number;
  /** How bright, and how much brighter the crests are. */
  lit: number;
  crest: number;
  /** Shares of the height over which the light fades out at the top and the bottom, and a dark strip above it in pixels. */
  fade: readonly [top: number, bottom: number];
  calm: number;
};

/** What a scene may have in front of it: any text, the header's links in its top HEADER pixels, or nothing. */
type Front = "text" | "header" | "nothing";
type Shape = Omit<Look, "lit" | "calm"> & { front: Front; lit: Record<Theme, number> };

export const HEADER = 60;

const page = { thin: 0.27, wide: 0.28, wave: 0.12, bend: 1, fade: [0.3, 0.2] } as const;
const bright = { ...page, crest: 0.75, lit: { light: 0.78, dark: 1 } };
const dim = { ...page, crest: 0.1, lit: { light: 0.24, dark: 0.2 } };

export const SCENES: Record<Scene, Shape> = {
  dictation: { ...bright, front: "header", slope: 0.13, cy: 0.6, seed: 1.1 },
  meetings: { ...bright, front: "nothing", slope: 0.3, cy: 0.5, seed: 2.2 },
  onboarding: { ...bright, front: "nothing", slope: 0.17, cy: 0.46, seed: 0.9, bend: 1.05 },
  words: { ...dim, front: "text", slope: -0.26, cy: 0.5, seed: 5.1 },
  settings: { ...dim, front: "text", slope: 0.3, cy: 0.62, seed: 8, lit: { light: 0.17, dark: 0.16 } },
};

/** Green, teal, blue, violet: the glow, and the crest. */
const COLOURS: Record<Theme, readonly (readonly [Rgb, Rgb])[]> = {
  light: [
    [[52, 214, 132], [214, 255, 228]],
    [[32, 204, 206], [220, 255, 252]],
    [[78, 116, 250], [206, 222, 255]],
    [[158, 96, 246], [250, 224, 255]],
  ],
  dark: [
    [[38, 236, 128], [168, 255, 196]],
    [[18, 214, 206], [178, 255, 248]],
    [[40, 72, 250], [128, 170, 255]],
    [[138, 58, 244], [242, 190, 255]],
  ],
};

type Fold = { place: number; drift: number; bend: number; speed: number; phase: number; glow: number; light: number; wave: number; offset: number };
const FOLDS: readonly Fold[] = [
  { place: -0.4, drift: 0.17, bend: 1.05, speed: 0.3, phase: 0.2, glow: 0.62, light: 0.95, wave: 0.8, offset: 0 },
  { place: -0.08, drift: 0.24, bend: 1.45, speed: -0.24, phase: 1.9, glow: 0.44, light: 1, wave: 1.15, offset: 1.6 },
  { place: 0.2, drift: 0.22, bend: 0.85, speed: 0.18, phase: 3.4, glow: 0.52, light: 0.95, wave: 0.7, offset: 3.4 },
  { place: 0.46, drift: 0.2, bend: 1.25, speed: -0.2, phase: 4.9, glow: 0.36, light: 1, wave: 0.95, offset: 5.2 },
];

// exp() is most of the cost, so its shapes come from tables over 0..REACH: the glow above a fold, the soft edge under
// it, the crest, and the opacity of a pixel.
const TABLE = 2048;
const REACH = 4;
const table = (f: (x: number) => number) => Float32Array.from({ length: TABLE + 1 }, (_, i) => f((i / TABLE) * REACH));
const GLOW = table((x) => Math.exp(-x * 1.7));
const UNDER = table((x) => Math.exp(-x * x * 1.1));
const CREST = table((x) => Math.exp(-x * x * 0.8));
const ALPHA = table((x) => 255 * (1 - Math.exp(-1.25 * x)));

const clamp = (v: number, lo = 0, hi = 1) => (v < lo ? lo : v > hi ? hi : v);
const ease = (v: number) => {
  const k = clamp(v);
  return k * k * (3 - 2 * k);
};
const hash = (n: number) => {
  const x = Math.sin(n * 127.1) * 43758.5453;
  return x - Math.floor(x);
};
const noise = (x: number) => {
  const i = Math.floor(x);
  const a = hash(i);
  return a + (hash(i + 1) - a) * ease(x - i);
};

export type Picture = { width: number; height: number; data: Uint8ClampedArray<ArrayBuffer> };

/** The ribbon for an area of `w` by `h` CSS pixels, drawn at `scale`. `paint` needs a loudness, 0 to 1, per column. */
export function createRibbon(look: Look, theme: Theme, w: number, h: number, scale: number) {
  const width = Math.max(2, Math.round(w * scale));
  const height = Math.max(2, Math.round(h * scale));
  const data = new Uint8ClampedArray(width * height * 4);
  const colours = COLOURS[theme];
  const [r, g, b] = [new Float32Array(height), new Float32Array(height), new Float32Array(height)];
  const calm = look.calm * scale;
  const fade = Float32Array.from({ length: height }, (_, y) => ease((y - calm) / (height * look.fade[0])) * ease((height - 1 - y) / (height * look.fade[1])));

  function paint(t: number, loud: Float32Array): Picture {
    data.fill(0);
    for (let x = 0; x < width; x++) {
      const q = (x / scale / h) * look.bend + look.seed;
      const sway = 0.66 * Math.sin(q * 1.15 + t * 0.4) + 0.34 * Math.sin(q * 2.3 - t * 0.27 + 2);
      const middle = h * (look.cy - look.slope * (x / width - 0.5) * 2 + look.wave * sway);
      const thick = h * (look.thin + look.wide * loud[x]);
      const lit = (0.62 + 0.55 * loud[x]) * look.lit;
      const crest = TABLE / REACH / Math.max(1.1, thick * 0.045);
      const soft = Math.max(1.6, thick * 0.075);
      const under = TABLE / REACH / soft;
      r.fill(0);
      g.fill(0);
      b.fill(0);
      for (let i = 0; i < FOLDS.length; i++) {
        const f = FOLDS[i];
        const y0 = middle + thick * (f.place + f.drift * Math.sin(q * f.bend * 1.3 + f.phase + t * f.speed));
        const gain = lit * f.light * (0.6 + 0.4 * Math.sin(q * f.wave * 1.4 + f.offset + t * 0.22));
        const tall = thick * f.glow * (0.72 + 0.56 * noise(q * (i ? 2.2 : 4.4) + i * 11 + t * 0.15));
        const above = TABLE / REACH / tall;
        const [glow, line] = colours[i];
        // A fold only touches the rows it lights.
        const from = Math.max(0, Math.ceil((y0 - tall * 3) * scale));
        const to = Math.min(height - 1, Math.floor((y0 + soft * 3) * scale));
        for (let y = from; y <= to; y++) {
          const d = y / scale - y0;
          const far = d < 0 ? -d : d;
          const body = gain * (d < 0 ? GLOW[(far * above) | 0] : UNDER[(far * under) | 0]);
          const at = far * crest;
          const top = at < TABLE ? gain * look.crest * CREST[at | 0] : 0;
          r[y] += glow[0] * body + line[0] * top;
          g[y] += glow[1] * body + line[1] * top;
          b[y] += glow[2] * body + line[2] * top;
        }
      }
      for (let y = 0, i = x * 4; y < height; y++, i += width * 4) {
        const peak = Math.max(r[y], g[y], b[y]);
        if (peak < 1.2) continue;
        const full = 255 / peak;
        data[i] = r[y] * full;
        data[i + 1] = g[y] * full;
        data[i + 2] = b[y] * full;
        data[i + 3] = ALPHA[Math.min(TABLE, (peak * (TABLE / REACH / 255)) | 0)] * fade[y];
      }
    }
    return { width, height, data };
  }
  return { width, height, paint };
}

/** Loudness travels along the ribbon from its left end. This holds what each column has, and the ribbon's own time. */
export function createVoice(width: number, scale: number, speed: number, smooth: number, rest: number) {
  const past = new Float32Array(width).fill(rest);
  const loud = new Float32Array(width);
  const next = new Float32Array(width);
  const reach = Math.max(2, Math.round(width * smooth));
  let soft = rest;
  let carry = 0;
  let t = 0;
  return {
    get t() {
      return t;
    },
    /** Moves on by `dt` seconds at loudness `level`. */
    step(dt: number, level: number) {
      soft += (level - soft) * Math.min(1, dt * 7);
      t += dt * (0.55 + 0.9 * soft);
      carry += dt * speed * scale;
      const by = Math.min(width, Math.floor(carry));
      carry -= Math.floor(carry);
      past.copyWithin(by, 0, width - by);
      past.fill(soft, 0, by);
    },
    /** True once `level` has reached the far end, so another step at it would only pass the time. */
    settled: (level: number) => Math.abs(soft - level) < 0.01 && past.every((v) => Math.abs(v - level) < 0.01),
    /** The loudness per column, smoothed three times over a long stretch: a swell, never a spike. */
    loudness(): Float32Array {
      loud.set(past);
      for (let pass = 0; pass < 3; pass++) {
        let sum = 0;
        for (let i = -reach; i <= reach; i++) sum += loud[clamp(i, 0, width - 1)];
        for (let i = 0; i < width; i++) {
          next[i] = sum / (2 * reach + 1);
          sum += loud[Math.min(width - 1, i + reach + 1)] - loud[Math.max(0, i - reach)];
        }
        loud.set(next);
      }
      return loud;
    },
  };
}

/** Turns loudness readings (RMS, 30 a second) into 0 to 1, with a slow automatic gain so a quiet microphone counts. */
export function createMeter(): (rms: number) => number {
  let peak = -30;
  let out = 0;
  return (rms) => {
    const db = 20 * Math.log10(Math.max(rms, 1e-5));
    peak = Math.max(peak - 0.05, db, -42);
    const v = clamp((db - (peak - 26)) / 26);
    out += (v - out) * (v > out ? 0.3 : 0.09);
    return out;
  };
}

/**
 * Calls `frame` up to `rate` times a second while it returns true. Stops with the page out of sight, and does not start
 * again by itself. It sleeps between frames, because asking for every frame of the display costs more than the drawing.
 */
export function createLoop(rate: number, frame: (dt: number) => boolean) {
  const due = 1000 / rate;
  let on = false;
  let raf = 0;
  let timer = 0;
  let last = 0;
  const stop = () => {
    cancelAnimationFrame(raf);
    clearTimeout(timer);
    on = false;
    last = 0;
  };
  const ask = () => {
    raf = requestAnimationFrame(tick);
  };
  const tick = (now: number) => {
    // Displays run at other rates, so a frame that is nearly due counts.
    if (last && now - last < due - 5) return ask();
    const dt = last ? Math.min(0.1, (now - last) / 1000) : 1 / rate;
    last = now;
    if (document.visibilityState === "hidden" || !frame(dt)) return stop();
    // Half a frame of a 60 Hz display early, so the next one it draws is the one that is due.
    if (on) timer = window.setTimeout(ask, due - 1000 / 120);
  };
  return {
    stop,
    start() {
      if (on || document.visibilityState === "hidden") return;
      on = true;
      ask();
    },
    running: () => on,
  };
}

export function reducedMotion(): boolean {
  const system = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
  return system || document.documentElement.classList.contains("reduced-motion");
}

/** Pages are drawn small and stretched: the folds are soft, so nobody sees it. A wide window costs no more than this. */
const scaleOf = (w: number) => Math.min(0.3, 320 / w);
/** How loud a page's sky is when nobody speaks. */
const REST = 0.6;
const PAGE_RATE = 20;
const PAGE_SPEED = 90;
const PAGE_SMOOTH = 0.075;
/** In a strip lower than this the folds shrink to a squiggle, so it stays empty sky. */
const LOWEST = 140;

function ribbonOf(scene: Scene, theme: Theme, w: number, h: number) {
  const { front, lit, ...shape } = SCENES[scene];
  return createRibbon({ ...shape, lit: lit[theme], calm: front === "header" ? HEADER - 14 : 0 }, theme, w, h, scaleOf(w));
}

/** RGBA pixels of a scene for an area of `w` by `h` CSS pixels, at a time and a loudness. Pure: no canvas needed. */
export function renderAurora(scene: Scene, theme: Theme, w: number, h: number, { t = 0, level = REST } = {}): Picture {
  const ribbon = ribbonOf(scene, theme, w, h);
  return ribbon.paint(t, new Float32Array(ribbon.width).fill(level));
}

/**
 * Shows a scene in `canvas` and keeps it filled as the window changes. Returns the function that stops it.
 *
 * It stands still until VoiceFlow hears the microphone; then the voice travels through it, and it comes to rest again.
 * A scene behind text never moves, and neither does any with reduced motion or with the page out of sight.
 */
export function mountAurora(canvas: HTMLCanvasElement, scene: Scene, theme: Theme): () => void {
  let ribbon: ReturnType<typeof createRibbon> | null = null;
  let voice: ReturnType<typeof createVoice> | null = null;
  let level = REST;
  let heardAt = -Infinity;
  const hear = createMeter();

  const paint = () => {
    const ctx = canvas.getContext("2d");
    if (!ctx || !ribbon || !voice) return;
    const { width, height, data } = ribbon.paint(voice.t, voice.loudness());
    ctx.putImageData(new ImageData(data, width, height), 0, 0);
  };
  const loop = createLoop(PAGE_RATE, (dt) => {
    if (!ribbon || !voice || reducedMotion()) return false;
    if (performance.now() - heardAt > 400) level = REST;
    voice.step(dt, level);
    paint();
    return level !== REST || !voice.settled(REST);
  });
  const fit = () => {
    const [w, h] = [canvas.clientWidth, canvas.clientHeight];
    ribbon = h < LOWEST ? null : ribbonOf(scene, theme, w, h);
    canvas.width = ribbon?.width ?? 1;
    canvas.height = ribbon?.height ?? 1;
    voice = ribbon && createVoice(ribbon.width, scaleOf(w), PAGE_SPEED, PAGE_SMOOTH, REST);
    paint();
  };
  const sizes = new ResizeObserver(fit);
  sizes.observe(canvas);

  let off = () => {};
  let gone = false;
  if (SCENES[scene].front !== "text") {
    events.levelEvent
      .listen(({ payload }) => {
        if (reducedMotion()) return;
        level = hear(payload.rms ?? 0);
        heardAt = performance.now();
        loop.start();
      })
      .then((stop) => (gone ? stop() : (off = stop)))
      // Without a backend, as in some tests, the light just rests.
      .catch(() => {});
  }
  return () => {
    gone = true;
    off();
    loop.stop();
    sizes.disconnect();
  };
}
