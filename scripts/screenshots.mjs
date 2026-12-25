#!/usr/bin/env node
// The pictures in README.md: the real pages in a headless Chromium on the mock backend, so every word in them is made up.
// Usage: scripts/screenshots.mjs [dir]    default media/. Needs app/node_modules and a Chromium (VF_CHROMIUM, or one on PATH).
// Look at them before you commit them.
import { mkdirSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { launch } from "./browser.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const app = join(root, "app");
const out = resolve(process.argv[2] ?? join(root, "media"));
mkdirSync(out, { recursive: true });

/** The mock's dictations end just before this moment, so the picture is the same on any day and in any time zone. */
const NOW = Date.UTC(2026, 11, 24, 10, 0);
const CLOCK = `{ const late = Date.now() - ${NOW}, Real = Date;
  globalThis.Date = class extends Real { constructor(...a) { super(...(a.length ? a : [Real.now() - late])); } static now() { return Real.now() - late; } }; }`;

const vite = await import(pathToFileURL(createRequire(join(app, "package.json")).resolve("vite")));
process.env.VITE_MOCK = "1";
const server = await vite.createServer({ root: app, configFile: join(app, "vite.config.ts"), logLevel: "error", server: { port: 0, strictPort: false, host: "127.0.0.1" } });
await server.listen();
const { port } = server.httpServer.address();
const browser = await launch();
let failed = 0;
try {
  for (const look of ["light", "dark"]) {
    const page = await browser.page(974, 661);
    await page.media({ "prefers-color-scheme": look });
    await page.send("Emulation.setTimezoneOverride", { timezoneId: "UTC" });
    await page.send("Page.addScriptToEvaluateOnNewDocument", { source: CLOCK });
    await page.open(`http://127.0.0.1:${port}/?history=long&still`);
    await page.until(`document.querySelector("li[data-take]") && document.fonts.status === "loaded"`, 40_000);
    await page.run("new Promise((r) => setTimeout(r, 1500))");
    const file = join(out, `dictation-${look}.png`);
    writeFileSync(file, Buffer.from(await page.shot(), "base64"));
    failed += page.errors.length;
    console.log(page.errors.length ? "FAIL" : "PASS", file, page.errors.join("; "));
    await page.close();
  }
} finally {
  await browser.close();
  await server.close();
}
process.exit(failed ? 1 : 0);
