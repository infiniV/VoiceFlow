import { describe, expect, it } from "vitest";
import css from "./tokens.css?raw";

const TEXT = 4.5;
const EDGE = 3;

type Rgb = [number, number, number];
type Rgba = [number, number, number, number];
type Tokens = Record<string, Rgba>;

function colours(selector: string): Tokens {
  const block = new RegExp(`(?:^|\\n)${selector.replace(".", "\\.")} \\{([^}]*)\\}`).exec(css);
  if (!block) throw new Error(`tokens.css has no ${selector} block`);
  return Object.fromEntries(
    [...block[1].matchAll(/--([\w-]+):\s*#([0-9a-f]{6})([0-9a-f]{2})?;/gi)].map(([, name, rgb, a]) => {
      const n = parseInt(rgb, 16);
      return [name, [n >> 16, (n >> 8) & 255, n & 255, a ? parseInt(a, 16) / 255 : 1]];
    }),
  );
}

const over = ([r, g, b, a]: Rgba, [x, y, z]: Rgb): Rgb => [r * a + x * (1 - a), g * a + y * (1 - a), b * a + z * (1 - a)];

function luminance(c: Rgb): number {
  const [r, g, b] = c.map((v) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function ratio(a: Rgb, b: Rgb): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

const light = colours(":root");
const themes: Record<string, Tokens> = { light, dark: { ...light, ...colours(".dark") } };

const TEXT_ON_SKY = ["ink", "ink-2", "blue", "alert"];
const EDGE_ON_SKY = ["field", "blue"];
const PAIRS: [string, string][] = [
  ["paper", "ink"],
  ["paper", "alert"],
  ["ink", "select"],
  ["ink-2", "select"],
];

describe.each(Object.entries(themes))("contrast, %s", (name, t) => {
  const skies = ["sky-top", "sky-mid", "sky-low"].map((s) => over(t[s], [0, 0, 0]));
  const grounds = skies.flatMap((s) => [s, over(t.raised, s)]);
  const worst = (fg: string, on: Rgb[]) => Math.min(...on.map((g) => ratio(over(t[fg], g), g)));

  it.each(TEXT_ON_SKY)("--%s text reads on the sky and on fields", (fg) => {
    expect(worst(fg, grounds), `${name} --${fg}`).toBeGreaterThanOrEqual(TEXT);
  });
  it.each(EDGE_ON_SKY)("--%s edge shows against the sky and fields", (fg) => {
    expect(worst(fg, grounds), `${name} --${fg}`).toBeGreaterThanOrEqual(EDGE);
  });
  it.each(PAIRS)("--%s text reads on --%s", (fg, bg) => {
    const on = skies.map((s) => over(t[bg], s));
    expect(worst(fg, on), `${name} --${fg} on --${bg}`).toBeGreaterThanOrEqual(TEXT);
  });
});
