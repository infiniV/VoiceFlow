#!/usr/bin/env node
// A film and pictures of the live words in the pill, from the mock backend, so every word is made up. To look at, not a check:
// scripts/pill-check.mjs is the check. Usage: scripts/pill-film.mjs <dir>
// Needs app/node_modules, a Chromium (VF_CHROMIUM, or one on PATH) and an ffmpeg with VP9 (VF_FFMPEG, or one on PATH).
import { spawnSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { launch } from "./browser.mjs";

const app = join(dirname(fileURLToPath(import.meta.url)), "../app");
if (!process.argv[2]) throw new Error("usage: scripts/pill-film.mjs <dir>");
const out = resolve(process.argv[2]);
mkdirSync(out, { recursive: true });
const [WIDTH, HEIGHT, RATE] = [400, 104, 30];

process.env.VITE_MOCK = "1";
const { createServer } = await import(pathToFileURL(createRequire(join(app, "package.json")).resolve("vite")));
const server = await createServer({ root: app, logLevel: "error", server: { port: 0, strictPort: false, host: "127.0.0.1", hmr: false } });
await server.listen();
const base = `http://127.0.0.1:${server.httpServer.address().port}/overlay.html`;
const browser = await launch();
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** One take: `seconds` of words, then the pill's own end of it. */
async function film(name, query, seconds, still = false) {
  // The browser films one picture point per CSS pixel, so the page is drawn at twice its size.
  const page = await browser.page(WIDTH * 2, HEIGHT * 2, 1);
  await page.send("Page.addScriptToEvaluateOnNewDocument", { source: "document.addEventListener('DOMContentLoaded', () => (document.body.style.zoom = 2))" });
  if (still) await page.media({ "prefers-reduced-motion": "reduce" });
  const frames = [];
  page.on("Page.screencastFrame", ({ data, metadata, sessionId }) => {
    frames.push([metadata.timestamp, Buffer.from(data, "base64")]);
    void page.send("Page.screencastFrameAck", { sessionId });
  });
  await page.open(`${base}?${query}`);
  await page.until("document.querySelector('.pill')?.dataset.shown === 'true' && document.fonts.status === 'loaded'");
  await page.send("Page.startScreencast", { format: "jpeg", quality: 96 });
  await sleep(seconds * 1000);
  for (const [state, ms] of [["writing", 600], ["sent", 900], ["hidden", 600]]) {
    await page.run(`void window.pillEvent("${state}")`);
    await sleep(ms);
  }
  await page.send("Page.stopScreencast");
  if (page.errors.length) throw new Error(page.errors.join("; "));
  await page.close();
  // The page sends a frame when something changed. The film has one for every thirtieth of a second.
  const [from, to] = [frames[0][0], frames.at(-1)[0]];
  let at = 0;
  const even = Array.from({ length: Math.ceil((to - from) * RATE) }, (_, i) => {
    while (at + 1 < frames.length && frames[at + 1][0] <= from + i / RATE) at++;
    return frames[at][1];
  });
  const ffmpeg = process.env.VF_FFMPEG || "ffmpeg";
  const args = ["-y", "-loglevel", "error", "-f", "image2pipe", "-framerate", `${RATE}`, "-c:v", "mjpeg", "-i", "pipe:0", "-c:v", "libvpx-vp9", "-pix_fmt", "yuv420p", "-b:v", "0", "-crf", "24", join(out, `${name}.webm`)];
  const made = spawnSync(ffmpeg, args, { input: Buffer.concat(even), stdio: ["pipe", "inherit", "inherit"] });
  if (made.status !== 0) throw new Error(`${ffmpeg}: ${made.error?.message ?? `exit ${made.status}`}`);
  console.log(`${name}.webm: ${((to - from) | 0)} s, ${frames.length} frames from the page`);
  return even;
}

/** Every `every` seconds of a film, below each other in two columns. */
async function sheet(name, frames, every, first, count) {
  const rows = Math.ceil(count / 2);
  const page = await browser.page(WIDTH * 2, 58 * rows);
  await page.run(`document.body.style.cssText = "margin:0;display:grid;grid-auto-flow:column;grid-template:repeat(${rows},58px)/${WIDTH}px ${WIDTH}px"`);
  for (let i = 0; i < count; i++) {
    const jpeg = frames[Math.min(frames.length - 1, Math.round((first + i * every) * RATE))].toString("base64");
    await page.run(`(async () => { const img = Object.assign(new Image(), { src: "data:image/jpeg;base64,${jpeg}" }); await img.decode();
      const cell = document.createElement("div"); cell.style.cssText = "overflow:hidden"; img.style.cssText = "display:block;width:${WIDTH}px;margin-top:-23px"; cell.append(img); document.body.append(cell); })()`);
  }
  writeFileSync(join(out, `${name}.png`), Buffer.from(await page.shot(), "base64"));
  await page.close();
}

try {
  const [dark, light, still] = await Promise.all([
    film("live-words", "pill=recording-live&backdrop=dark", 13),
    film("live-words-after-a-tap", "pill=recording-live-tapped&backdrop=light&words=stop", 20),
    film("live-words-reduced-motion", "pill=recording-live&backdrop=dark", 11, true),
  ]);
  await sheet("live-words", dark, 0.6, 0.6, 16);
  await sheet("live-words-after-a-tap", light, 1.3, 0.3, 16);
  await sheet("live-words-reduced-motion", still, 0.7, 0.3, 14);
} finally {
  await browser.close();
  await server.close();
}
process.exit(0);
