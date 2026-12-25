#!/usr/bin/env node
// The pictures in README.md: the real pages in a headless Chromium on the mock backend, so every word in them is made up.
// `demo` is a film of the real pill over a drawn note window; nothing is pasted, the text is put there when the pill says so.
// Usage: scripts/screenshots.mjs [dir]    default media/. Needs app/node_modules, a Chromium (VF_CHROMIUM, or one on PATH) and
// an ffmpeg with WebP (VF_FFMPEG, or one on PATH).
// Look at them before you commit them.
import { spawnSync } from "node:child_process";
import { mkdirSync } from "node:fs";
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

/** What the demo shows: the start of what the mock says, then what gets written. */
const SAID = "south wall";
const WRITTEN = "So the tomatoes need more sun than I thought. Let's move them to the south wall.";
const SCENE = `<!doctype html><meta charset="utf-8"><link rel="stylesheet" href="/src/styles/fonts.css"><style>
  :root { --back: #e4e9f4; --win: #fff; --ink: #17202a; --dim: #5a6675; --line: #d5dbe5; --key: #fff; --on: #2563eb }
  @media (prefers-color-scheme: dark) { :root { --back: #131826; --win: #1b212d; --ink: #eef2f8; --dim: #98a4b5; --line: #2e3747; --key: #232b39; --on: #3b82f6 } }
  body { margin: 0; width: 800px; height: 430px; zoom: 1.5; overflow: hidden; background: var(--back); color: var(--ink); font: 500 17px/1.5 Jost }
  #note { position: absolute; left: 90px; top: 34px; width: 620px; height: 200px; box-sizing: border-box; border: 1px solid var(--line); border-radius: 12px; background: var(--win); box-shadow: 0 14px 40px #0002 }
  #note header { padding: 9px 18px; border-bottom: 1px solid var(--line); color: var(--dim); font-size: 14px }
  #note p { margin: 18px 24px; font-size: 21px }
  #cursor { display: inline-block; width: 2px; height: 1.15em; margin-left: 2px; vertical-align: -0.2em; background: var(--on) }
  iframe { position: absolute; left: 200px; top: 243px; width: 400px; height: 90px; border: 0; color-scheme: normal }
  #how { position: absolute; left: 0; right: 0; top: 348px; display: flex; gap: 10px; align-items: center; justify-content: center }
  kbd { padding: 5px 15px; border: 1px solid var(--line); border-bottom-width: 3px; border-radius: 8px; background: var(--key); font: inherit; transition: all 0.12s }
  .down kbd { background: var(--on); border-color: var(--on); color: #fff; transform: translateY(2px) }
  #say { width: 90px; margin-left: 8px; color: var(--dim) }
</style><div id="note"><header>Notes</header><p><span id="text"></span><span id="cursor"></span></p></div><iframe></iframe>
<div id="how"><kbd>Ctrl</kbd><kbd>Super</kbd><span id="say">Hold the key</span></div>`;

const vite = await import(pathToFileURL(createRequire(join(app, "package.json")).resolve("vite")));
process.env.VITE_MOCK = "1";
const server = await vite.createServer({ root: app, configFile: join(app, "vite.config.ts"), logLevel: "error", server: { port: 0, strictPort: false, host: "127.0.0.1", hmr: false },
  plugins: [{ name: "scene", configureServer: (s) => void s.middlewares.use("/scene", (_, res) => res.setHeader("content-type", "text/html").end(SCENE)) }] });
await server.listen();
const { port } = server.httpServer.address();
const browser = await launch();
let failed = 0;

const click = (name) => `(() => { const b = [...document.querySelectorAll("button, a")].find((e) => e.textContent.trim() === ${JSON.stringify(name)}); b?.click(); return b; })()`;
const shows = (text) => `document.body.innerText.includes(${JSON.stringify(text)})`;
/** `ready` is a text the picture has to show. `press` is a button to press first. */
const PICTURES = {
  dictation: { url: "/?history=long&still", ready: "The upload queue" },
  words: { url: "/?still#/words", ready: "Is this right?", clip: { x: 89, y: 170, width: 796, height: 226 } },
  meeting: { url: "/#/meetings/record", ready: "Record a meeting", press: "Start recording", wait: 7000 },
  transcript: { url: "/?still#/meetings/3", ready: "What was said" },
};

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** WebP, because a PNG of the light is five times as large. `more` goes before the input. */
function webp(file, input, more, codec) {
  const ffmpeg = process.env.VF_FFMPEG || "ffmpeg";
  const made = spawnSync(ffmpeg, ["-y", "-loglevel", "error", "-f", "image2pipe", ...more, "-i", "pipe:0", ...codec, file], { input, stdio: ["pipe", "inherit", "inherit"] });
  if (made.status !== 0) throw new Error(`${ffmpeg}: ${made.error?.message ?? `exit ${made.status}`}`);
}
const still = (file, png) => webp(file, png, ["-c:v", "png"], ["-c:v", "libwebp", "-quality", "88"]);

/** Hold the key, talk, let go, and the text is there. */
async function demo(look) {
  const page = await browser.page(1200, 645, 1);
  await page.media({ "prefers-color-scheme": look });
  await page.open(`http://127.0.0.1:${port}/scene`);
  await page.until('document.querySelector("iframe") && document.fonts.status === "loaded"');
  const pill = (expression) => `(() => { const w = document.querySelector("iframe").contentWindow; return ${expression}; })()`;
  const say = (text, down) => page.run(`document.querySelector("#say").textContent = ${JSON.stringify(text)}; document.querySelector("#how").className = "${down ? "down" : ""}"`);
  let talking;
  const frames = await page.film(15, async () => {
    await sleep(1200);
    await page.run(`document.querySelector("iframe").src = "/overlay.html?pill=recording-live"`);
    await page.until(pill(`w.document.querySelector(".pill")?.dataset.shown === "true"`));
    await say("and talk", true);
    await page.until(pill(`w.document.body.textContent.includes(${JSON.stringify(SAID)})`), 20_000);
    await sleep(700);
    talking = Buffer.from(await page.shot(), "base64");
    await say("Let go", false);
    await page.run(pill('void w.pillEvent("writing")'));
    await sleep(500);
    await page.run(pill('void w.pillEvent("sent")'));
    await page.run(`document.querySelector("#text").textContent = ${JSON.stringify(WRITTEN)}`);
    await sleep(1100);
    await page.run(pill('void w.pillEvent("hidden")'));
    await sleep(2400);
  });
  if (page.errors.length) throw new Error(page.errors.join("; "));
  await page.close();
  webp(join(out, `demo-${look}.webp`), Buffer.concat(frames), ["-framerate", "15", "-c:v", "mjpeg"], ["-c:v", "libwebp_anim", "-quality", "88", "-loop", "0"]);
  still(join(out, `demo-still-${look}.webp`), talking);
  console.log(`PASS demo-${look}, ${Math.round(frames.length / 15)} s`);
}

async function shoot(name, look) {
  const { url, ready, press, clip, wait = 1500 } = PICTURES[name];
  const page = await browser.page(974, 661);
  await page.media({ "prefers-color-scheme": look });
  await page.send("Emulation.setTimezoneOverride", { timezoneId: "UTC" });
  await page.send("Page.addScriptToEvaluateOnNewDocument", { source: CLOCK });
  await page.open(`http://127.0.0.1:${port}${url}`);
  await page.until(`${shows(ready)} && document.fonts.status === "loaded"`, 40_000);
  if (press) await page.until(click(press));
  await sleep(wait);
  const file = join(out, `${name}-${look}.webp`);
  still(file, Buffer.from(await page.shot(clip), "base64"));
  failed += page.errors.length;
  console.log(page.errors.length ? "FAIL" : "PASS", file, page.errors.join("; "));
  await page.close();
}

try {
  // The first page makes Vite build the app; the rest then load at once.
  await shoot("dictation", "light");
  await Promise.all(Object.keys(PICTURES).flatMap((name) => ["light", "dark"].filter((look) => name !== "dictation" || look !== "light").map((look) => shoot(name, look))));
  // One after the other: a film needs the processor for itself.
  for (const look of ["light", "dark"]) await demo(look);
} finally {
  await browser.close();
  await server.close();
}
process.exit(failed ? 1 : 0);
