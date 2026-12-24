#!/usr/bin/env node
// Setup in a real browser, headless, on the mock backend: one picture of every state, in light, dark and at the smallest
// window. Fails when a page scrolls sideways, throws, cuts off a button, or puts words on the bright light.
// Usage: scripts/setup-shots.mjs <dir> [state, or how it starts]    needs app/node_modules and a Chromium (VF_CHROMIUM, or one on PATH)
import { mkdirSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { launch } from "./browser.mjs";

const app = join(dirname(fileURLToPath(import.meta.url)), "..", "app");
if (!process.argv[2]) throw new Error("usage: scripts/setup-shots.mjs <dir>");
const out = resolve(process.argv[2]);
mkdirSync(out, { recursive: true });

const MODEL = "cohere-2-nano-q8";
const SAID = "Look at the failing test, tell me why it fails, and don't change anything yet.";
const emit = (event, payload) => `import("/src/lib/bindings.ts").then((m) => m.events.${event}.emit(${JSON.stringify(payload)}))`;
const press = (name) => `[...document.querySelectorAll("button")].find((b) => b.textContent === ${JSON.stringify(name)}).click()`;
const model = (status) => emit("modelEvent", { id: MODEL, status });
const loading = (done) => model({ Downloading: { done: done * 1e6, total: 527_797_280, bps: 9_000_000 } });
const stopped = [loading(212), model({ Failed: { error: "error sending request" } })];
const wait = (ms) => `new Promise((r) => setTimeout(r, ${ms}))`;
const voice = `(async () => { const { events } = await import("/src/lib/bindings.ts");
  for (let i = 0; i < 90; i++) { await events.levelEvent.emit({ rms: 0.05 + 0.2 * Math.abs(Math.sin(i / 7)) }); await new Promise((r) => setTimeout(r, 33)); } })()`;
const talk = [emit("phaseEvent", { Recording: { s: 1, mode: "Hold", since_ms: 0 } })];
const wrote = (delivery) => [...talk, emit("phaseEvent", { Transcribing: { s: 1 } }), emit("deliveredEvent", { text: SAID, delivery })];
const landed = `(() => { const box = document.querySelector("textarea"); const data = new DataTransfer(); data.setData("text", ${JSON.stringify(SAID)});
  box.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true }));
  Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value").set.call(box, ${JSON.stringify(SAID)}); box.dispatchEvent(new Event("input", { bubbles: true })); })()`;
const pasted = [...talk, landed, emit("phaseEvent", { Transcribing: { s: 1 } }), emit("deliveredEvent", { text: SAID, delivery: { Sent: { method: "VirtualKeyboard" } } })];
const notThere = { Failed: { error: `model ${MODEL} is not downloaded` } };
const kept = [...talk, emit("phaseEvent", { Transcribing: { s: 1 } }), emit("takeEvent", { id: 7, outcome: notThere, notice: null })];

/** name: [query, step it opens at, what happens there] */
const STATES = {
  "1-start": ["nomodel", 0, []],
  "1-older-history": ["nomodel&v1", 0, []],
  "2-speak": ["nomodel", 1, [loading(148), voice]],
  "2-silent": ["nomodel", 1, [loading(148), wait(5_300)]],
  "2-download-failed": ["nomodel", 1, stopped],
  "2-no-microphone": ["nomodel&nomic", 1, [loading(148)]],
  "3-key": ["nomodel", 2, [loading(391)]],
  "3-listening": ["nomodel", 2, [loading(391), ...talk, voice]],
  "3-kept": ["nomodel", 2, [loading(480), ...kept]],
  "3-desktop-needs-lines": ["nomodel&desktop=lines", 2, [loading(391)]],
  "3-pick-another-key": ["nomodel&desktop=otherkey", 2, [loading(391)]],
  "3-cannot-paste": ["desktop=copy", 2, []],
  "3-allow-pasting": ["desktop=asks", 2, []],
  "4-done": ["", 2, pasted],
  "4-done-only-copied": ["desktop=copy", 2, wrote({ NotPasted: { reason: "VoiceFlow could not press the paste keys.", press: "CtrlV", rest: false } })],
  "4-done-not-pasted": ["", 2, wrote({ NotPasted: { reason: "You had moved to another window.", press: "CtrlV", rest: false } })],
  "4-skipped": ["nomodel", 2, [loading(391), press("Skip")]],
};
const only = process.argv[3];
const LOOKS = { light: [974, 661, "light"], dark: [974, 661, "dark"], "small-light": [713, 487, "light"], "small-dark": [713, 487, "dark"] };

/** What a person could not use: sideways scrolling, a control outside the page, words over the light. */
const JUDGE = `(() => {
  const bad = [], root = document.documentElement;
  if (root.scrollWidth > innerWidth) bad.push("scrolls sideways: " + root.scrollWidth);
  const light = document.querySelector(".ob canvas").getBoundingClientRect();
  for (const el of document.querySelectorAll(".ob button, .ob select, .ob p, .ob h1, .ob li, .ob textarea")) {
    // Inside a closed fold it still has a place, but nobody sees it.
    if (!el.checkVisibility()) continue;
    const r = el.getBoundingClientRect(), what = (el.textContent || el.tagName).slice(0, 40);
    if (r.width && (r.left < 0 || r.right > innerWidth + 1)) bad.push("cut off: " + what);
    if (light.height > 1 && r.bottom > light.top + 1 && r.top < light.bottom - 1) bad.push("on the light: " + what);
  }
  // The light draws nothing in a low strip, and step 2 is about looking at it.
  if (document.body.innerText.includes("What you see below") && document.querySelector(".ob canvas").width < 2) bad.push("no light to look at");
  for (const acts of document.querySelectorAll(".ob main .acts")) {
    const middles = [...acts.querySelectorAll("button, select")].map((c) => { const r = c.getBoundingClientRect(); return r.top + r.height / 2; });
    if (Math.max(...middles) - Math.min(...middles) > 12) bad.push("a button fell to the next line");
  }
  return bad;
})()`;

const vite = await import(pathToFileURL(createRequire(join(app, "package.json")).resolve("vite")));
process.env.VITE_MOCK = "1";
const server = await vite.createServer({ root: app, configFile: join(app, "vite.config.ts"), logLevel: "error", server: { port: 0, strictPort: false, host: "127.0.0.1" } });
await server.listen();
const { port } = server.httpServer.address();
const browser = await launch();
let failed = 0;
try {
  const warm = await browser.page(974, 661);
  await warm.open(`http://127.0.0.1:${port}/?fresh&still`);
  await warm.until(`document.querySelector(".ob h1")`, 40_000);
  await warm.close();
  const shoot = async ([look, [w, h, scheme]]) => {
    const page = await browser.page(w, h);
    const base = `http://${look}.localhost:${port}/`;
    await page.media({ "prefers-color-scheme": scheme });
    for (const [name, [query, step, acts]] of Object.entries(STATES)) {
      if (only && !name.startsWith(only)) continue;
      await page.open(`${base}?fresh&still&${query.includes("desktop") ? "" : "desktop=ready&"}${query}&at=${name}`);
      await page.until(`location.search.endsWith("at=${name}") && document.querySelector(".ob h1")`);
      if (step) {
        await page.run(`(async () => localStorage.setItem("setup-step", JSON.stringify({ dir: (await import("/src/mock/fixtures.ts")).pathsFixture().data_dir, step: ${step} })))()`);
        await page.send("Page.reload");
        await page.until(`document.querySelector(".ob h1") && document.body.innerText.includes("${step + 1} of 3")`);
      }
      await page.run(wait(150));
      for (const act of acts) await page.run(act);
      await page.run(wait(150));
      const bad = [...(await page.run(JUDGE)), ...page.errors.splice(0)];
      failed += bad.length;
      console.log(bad.length ? "FAIL" : "PASS", `${look}/${name}`, bad.join("; "));
      const { cssContentSize } = await page.send("Page.getLayoutMetrics");
      const { data } = await page.send("Page.captureScreenshot", { format: "png", captureBeyondViewport: true, clip: { x: 0, y: 0, width: w, height: Math.max(h, cssContentSize.height), scale: 1 } });
      writeFileSync(join(out, `${name}-${look}.png`), Buffer.from(data, "base64"));
      await page.run("localStorage.clear()");
    }
    await page.close();
  };
  // Two at a time. Each look has its own host name, so they do not share the browser's storage.
  const looks = Object.entries(LOOKS);
  await Promise.all([0, 1].map(async () => {
    for (let look; (look = looks.shift()); ) await shoot(look);
  }));
} finally {
  await browser.close();
  await server.close();
}
process.exit(failed ? 1 : 0);
