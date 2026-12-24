import { describe, expect, it } from "vitest";
import { engineLabel, plural } from "@/lib/format";

describe("plural", () => {
  it("uses the singular for exactly one", () => {
    expect(plural(1, "word")).toBe("1 word");
    expect(plural(0, "word")).toBe("0 words");
    expect(plural(2, "entry", "entries")).toBe("2 entries");
    expect(plural(1204, "word")).toBe((1204).toLocaleString() + " words");
  });
});

// "1 words" shipped because counts were written as `{n} words`. Every count goes through plural().
describe("no hand-pluralised counts in the UI", () => {
  const sources = import.meta.glob<string>(["/src/**/*.{ts,tsx}", "!/src/**/*.test.*", "!/src/lib/bindings.ts", "!/src/mock/**"], {
    query: "?raw",
    import: "default",
    eager: true,
  });
  const bare = /\}\s?(words|hits|rules|dictations|entries|segments|recordings|prompts|models|minutes|seconds|corrections|candidates|days|items)\b(?!\s*=)/;
  const ternary = /=== 1 \? "/;
  it("finds the sources", () => expect(Object.keys(sources).length).toBeGreaterThan(10));
  it.each(Object.entries(sources))("%s", (_, text) => {
    const bad = text
      .split("\n")
      .map((l, i) => [i + 1, l] as const)
      .filter(([, l]) => bare.test(l) || ternary.test(l));
    expect(bad, "use plural(n, one, many) from @/lib/format").toEqual([]);
  });
});

describe("engineLabel", () => {
  const info = (backend: string) => ({ model: "m", backend, load_ms: 1 });
  it("names the processor or the graphics card in plain words", () => {
    expect(engineLabel(info("cpu"))).toBe("Running on the processor");
    expect(engineLabel(info("vulkan:NVIDIA GeForce RTX 3060 Laptop GPU"))).toBe("Running on your graphics card (NVIDIA GeForce RTX 3060 Laptop GPU)");
    expect(engineLabel(info("vulkan"))).toBe("Running on your graphics card");
    expect(engineLabel(null)).toMatch(/No model loaded/);
  });
});
