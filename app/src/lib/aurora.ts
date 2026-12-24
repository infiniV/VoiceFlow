/**
 * The light behind each page. This is a still stand-in: U22 replaces the drawing with the moving, voice-driven ribbon.
 * Pages only call `mountAurora`, so nothing outside this file changes then. What has to stay true:
 *
 * 1. Wide folds with soft edges. Never bars, rays or a waveform.
 * 2. Text stays readable. A scene that lies behind text is dim enough for 4.5:1 at every pixel, and one that runs under
 *    the header keeps that strip calm. contrast.test.ts reads the pixels of `renderAurora` to check both.
 */
export type Scene = "dictation" | "meetings" | "onboarding" | "words" | "settings";
export type Theme = "light" | "dark";

type Rgb = readonly [number, number, number];

/** What a scene may have in front of it: any text, the header's links in its top HEADER pixels, or nothing. */
type Front = "text" | "header" | "nothing";
type Shape = { front: Front; slope: number; cy: number; seed: number; crest: number; lit: Record<Theme, number> };

export const HEADER = 60;

const bright = { crest: 0.75, lit: { light: 0.78, dark: 1 } };
const dim = { crest: 0.1, lit: { light: 0.24, dark: 0.2 } };

export const SCENES: Record<Scene, Shape> = {
  dictation: { front: "header", slope: 0.13, cy: 0.6, seed: 1.1, ...bright },
  meetings: { front: "nothing", slope: 0.3, cy: 0.5, seed: 2.2, ...bright },
  onboarding: { front: "nothing", slope: 0.17, cy: 0.46, seed: 0.9, ...bright },
  words: { front: "text", slope: -0.26, cy: 0.5, seed: 5.1, ...dim },
  settings: { front: "text", slope: 0.3, cy: 0.62, seed: 8, crest: 0.1, lit: { light: 0.17, dark: 0.16 } },
};

/** Green, teal, blue, violet: each fold has a glow and a brighter crest. */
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

type Fold = { place: number; drift: number; bend: number; phase: number; glow: number; light: number; wave: number; offset: number };
const FOLDS: readonly Fold[] = [
  { place: -0.4, drift: 0.17, bend: 1.05, phase: 0.2, glow: 0.62, light: 0.95, wave: 0.8, offset: 0 },
  { place: -0.08, drift: 0.24, bend: 1.45, phase: 1.9, glow: 0.44, light: 1, wave: 1.15, offset: 1.6 },
  { place: 0.2, drift: 0.22, bend: 0.85, phase: 3.4, glow: 0.52, light: 0.95, wave: 0.7, offset: 3.4 },
  { place: 0.46, drift: 0.2, bend: 1.25, phase: 4.9, glow: 0.36, light: 1, wave: 0.95, offset: 5.2 },
];

/** Drawn small and stretched: the folds are soft, so the page never shows it. */
const SCALE = 0.4;
const THICKNESS = 0.44;
/** In a strip lower than this the folds shrink to a squiggle, so it stays empty sky. */
const LOWEST = 140;

const ease = (v: number) => {
  const k = Math.min(1, Math.max(0, v));
  return k * k * (3 - 2 * k);
};

export type Picture = { width: number; height: number; data: Uint8ClampedArray<ArrayBuffer> };

/** RGBA pixels of a scene for an area of `w` by `h` CSS pixels. Pure, so tests can read it without a canvas. */
export function renderAurora(scene: Scene, theme: Theme, w: number, h: number): Picture {
  const { front, slope, cy, seed, crest: shine, lit } = SCENES[scene];
  const width = Math.max(2, Math.round(w * SCALE));
  const height = Math.max(2, Math.round(h * SCALE));
  const data = new Uint8ClampedArray(width * height * 4);
  const thick = h * THICKNESS;
  const crest = Math.max(1.1, thick * 0.045);
  const under = Math.max(1.6, thick * 0.075);
  const calm = front === "header" ? (HEADER - 14) * SCALE : 0;
  for (let x = 0; x < width; x++) {
    const q = x / SCALE / h + seed;
    const middle = h * (cy - slope * (x / width - 0.5) * 2 + 0.12 * (0.66 * Math.sin(q * 1.15) + 0.34 * Math.sin(q * 2.3 + 2)));
    const folds = FOLDS.map((f, i) => ({
      y: middle + thick * (f.place + f.drift * Math.sin(q * f.bend * 1.3 + f.phase)),
      gain: 0.95 * lit[theme] * f.light * (0.6 + 0.4 * Math.sin(q * f.wave * 1.4 + f.offset)),
      glow: thick * f.glow,
      colour: COLOURS[theme][i],
    }));
    for (let y = 0; y < height; y++) {
      let r = 0;
      let g = 0;
      let b = 0;
      for (const f of folds) {
        const d = y / SCALE - f.y;
        const body = f.gain * (d < 0 ? Math.exp((d / f.glow) * 1.7) : Math.exp(-1.1 * (d / under) ** 2));
        const line = f.gain * shine * Math.exp(-0.8 * (d / crest) ** 2);
        if (body + line < 0.004) continue;
        r += f.colour[0][0] * body + f.colour[1][0] * line;
        g += f.colour[0][1] * body + f.colour[1][1] * line;
        b += f.colour[0][2] * body + f.colour[1][2] * line;
      }
      const peak = Math.max(r, g, b);
      if (peak < 1.2) continue;
      const fade = ease((y - calm) / (height * 0.3)) * ease((height - 1 - y) / (height * 0.2));
      data.set([(r * 255) / peak, (g * 255) / peak, (b * 255) / peak, 255 * (1 - Math.exp((-1.25 * peak) / 255)) * fade], (y * width + x) * 4);
    }
  }
  return { width, height, data };
}

/** Shows a scene in `canvas` and keeps it filled as the window changes. Returns the function that stops it. */
export function mountAurora(canvas: HTMLCanvasElement, scene: Scene, theme: Theme): () => void {
  const paint = () => {
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    if (canvas.clientHeight < LOWEST) return;
    const { width, height, data } = renderAurora(scene, theme, canvas.clientWidth, canvas.clientHeight);
    canvas.width = width;
    canvas.height = height;
    ctx.putImageData(new ImageData(data, width, height), 0, 0);
  };
  const sizes = new ResizeObserver(paint);
  sizes.observe(canvas);
  return () => sizes.disconnect();
}
