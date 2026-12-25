#!/usr/bin/env node
// The pill in a real browser, headless, on the mock backend. Fails unless:
//   1. every state is a different picture in greyscale (and a state is NOT different from itself in other colours);
//   2. its words are the ones in docs/v2/redo/answers/design.md Q5, readable (4.5:1) and inside the overlay window;
//   3. a page loaded in the middle of a take shows the take, with its time;
//   4. nothing runs while the pill is hidden, and reduced motion is one still picture;
//   5. the words of a take come in whole, stay readable over the brightest light, are gone with the take, and change the
//      width of the pill once; with reduced motion a word never changes its place.
// Usage: scripts/pill-check.mjs [--shots <dir>]    needs app/node_modules and a Chromium (VF_CHROMIUM, or one on PATH)
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { launch } from "./browser.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const app = join(root, "app");
const at = process.argv.indexOf("--shots");
const shots = at > 0 ? resolve(process.argv[at + 1]) : null;
if (shots) mkdirSync(shots, { recursive: true });
const keep = (name, png) => shots && writeFileSync(join(shots, `${name}.png`), Buffer.from(png, "base64"));

/** What each state says, as read by a person: keys count as words. */
const WORDS = {
  recording: "",
  "recording-long": /^1:2\d$/,
  "recording-tapped": /^1:2\d Tap F9 to finish$/,
  "recording-quiet": /^2:1\d Still listening$/,
  "recording-wide": /^(19:59|20:0\d) Tap Ctrl Super to finish$/,
  "recording-live": /^So the tomatoes need more/,
  writing: "",
  sent: "",
  "not-pasted": "Couldn't paste here It's copied. Press Ctrl V",
  "not-pasted-terminal": "Couldn't paste here It's copied. Press Ctrl Shift V",
  "not-pasted-rest": "Only part was pasted Go back and press Ctrl Shift V for the rest",
  "no-words": "Heard you, but no words It's kept. Ctrl Alt F to try again",
  "no-text": "No text came back It's kept. Ctrl Alt F to try again",
  "no-text-kept": "No text came back It's kept in VoiceFlow.",
  "no-text-lost": "No text came back It wasn't kept. Say it again.",
  "kept-quiet": "Stopped after a long silence The text is in history.",
  "kept-limit": "Stopped after 30 minutes The text is in history.",
  "kept-mic": "The microphone went away The text is in history.",
  "kept-disk": "Couldn't save more audio The text is in history.",
  "kept-restart": "Recovered a dictation The text is in history.",
  silent: "No sound from Blue Yeti Is it muted?",
  "silent-wide": /^No sound from HD Pro Webcam/,
  nothing: "Nothing heard",
  "no-mic": "No microphone found",
  "other-mic": "Using Built-in Audio Analog Stereo Your headset keeps its music quality.",
};
/** Two pictures are different when this share of the window's pixels differ by more than STEP grey levels. */
const SHARE = 0.01;
const STEP = 40;
const TABS = 6;
/** The words of a take are at full strength from here to the end of their line: the mask of `.said` in overlay.css. */
const FADE = 96;

let failed = 0;
const check = (ok, name, detail = "") => {
  if (!ok) failed++;
  console.log(`${ok ? "PASS" : "FAIL"} ${name}${detail ? ` :: ${detail}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

process.env.VITE_MOCK = "1";
const { createServer } = await import(pathToFileURL(createRequire(join(app, "package.json")).resolve("vite")));
const server = await createServer({ root: app, logLevel: "error", server: { port: 0, strictPort: false, host: "127.0.0.1", hmr: false } });
await server.listen();
const base = `http://127.0.0.1:${server.httpServer.address().port}/overlay.html`;
const size = /OVERLAY_SIZE: \(f64, f64\) = \(([\d.]+), ([\d.]+)\)/.exec(readFileSync(join(root, "app/src-tauri/src/windows.rs"), "utf8"));
const [width, height] = size ? [Number(size[1]), Number(size[2])] : [320, 72];
const browser = await launch();

/** Runs `body` in the page with `d`, the pixels of a PNG, and `img`. No image library is needed. */
const pixels = (page, png, body) =>
  page.run(`(async () => {
    const img = new Image(); img.src = "data:image/png;base64,${png}"; await img.decode();
    const c = Object.assign(document.createElement("canvas"), { width: img.width, height: img.height }), x = c.getContext("2d");
    x.drawImage(img, 0, 0);
    ${body}
  })()`);
const grey = (page, png) =>
  pixels(page, png, `const d = x.getImageData(0, 0, c.width, c.height).data, out = [];
    for (let i = 0; i < d.length; i += 4) out.push(Math.round(0.2126 * d[i] + 0.7152 * d[i + 1] + 0.0722 * d[i + 2]));
    return out;`);
const share = (a, b) => a.reduce((n, v, i) => n + (Math.abs(v - b[i]) > STEP), 0) / a.length;

/** The ink over the lightest pixel behind any word. */
async function contrast(page) {
  const [ink, areas] = await page.run(`(() => { const pill = document.querySelector(".pill"), out = [];
    const w = document.createTreeWalker(pill, NodeFilter.SHOW_TEXT);
    // The words of a take fade where they go back into the light; all others have to be readable.
    const said = pill.querySelector(".said")?.getBoundingClientRect(), from = said ? said.x + ${FADE} : 0, to = said ? said.right : innerWidth;
    for (let n; (n = w.nextNode()); ) { const r = document.createRange(), mine = n.parentElement.closest(".said"); r.selectNodeContents(n);
      for (const b of r.getClientRects()) { const x = mine ? Math.max(b.x, from) : b.x, end = mine ? Math.min(b.right, to) : b.right; if (end > x) out.push([x, b.y, end - x, b.height]); } }
    const ink = getComputedStyle(pill).color;
    document.head.append(Object.assign(document.createElement("style"), { textContent: ".pill, .pill * { color: transparent !important; border-color: transparent !important }" })); return [ink, out]; })()`);
  return pixels(page, await page.shot(), `
    const lum = (r, g, b) => { const [x, y, z] = [r, g, b].map((v) => (v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4); return 0.2126 * x + 0.7152 * y + 0.0722 * z; };
    const fg = lum(...${JSON.stringify(ink)}.match(/[\\d.]+/g).map(Number)), s = img.width / innerWidth; let low = 99;
    for (const a of ${JSON.stringify(areas)}) { const d = x.getImageData(a[0] * s, a[1] * s, Math.max(1, a[2] * s), Math.max(1, a[3] * s)).data;
      for (let i = 0; i < d.length; i += 4) { const bg = lum(d[i], d[i + 1], d[i + 2]); low = Math.min(low, (Math.max(fg, bg) + 0.05) / (Math.min(fg, bg) + 0.05)); } }
    return low;`);
}

const SETTLED = "document.querySelector('.pill')?.dataset.shown === 'true' && document.fonts.status === 'loaded'";
const text = "document.querySelector('.pill').innerText.replace(/\\s+/g, ' ').trim()";
const STATE = "document.querySelector('.pill').dataset.state";
/** Counts frames and animations that ran in the page over 600 ms. */
const BUSY = `(async () => { let n = 0; const real = window.requestAnimationFrame; window.requestAnimationFrame = (f) => real((t) => (n++, f(t)));
  await new Promise((r) => setTimeout(r, 600)); window.requestAnimationFrame = real; return n + document.getAnimations().length; })()`;

async function show(page, state, query = "") {
  await page.open(`${base}?pill=${state}&backdrop=dark${query}`);
  await page.until(SETTLED);
  await sleep(state.startsWith("recording") ? 4500 : 600); // the entrance ends, and the voice reaches the far end of the light
}

const pictures = new Map();
let recoloured;
async function look(page, state) {
  const words = WORDS[state];
  await show(page, state);
  const png = await page.shot();
  pictures.set(state, await grey(page, png));
  keep(`pill-${state}-dark`, png);
  if (shots) {
    await page.run(`void (document.body.style.background = "#e6ebee")`);
    keep(`pill-${state}-light`, await page.shot());
    await page.run(`void (document.body.style.background = "#14181b")`);
  }
  const said = await page.run(text);
  check(words instanceof RegExp ? words.test(said) : words === said, `words.${state}`, JSON.stringify(said));
  const box = await page.run(`(() => { const r = document.querySelector(".pill").getBoundingClientRect(); return [r.left, r.top, innerWidth - r.right, innerHeight - r.bottom]; })()`);
  check(Math.min(...box) >= 12, `fits.${state}`, `margins ${box.map(Math.round).join(" ")} px in ${width}x${height}`);
  if (said) {
    const worst = await contrast(page);
    check(worst >= 4.5, `contrast.${state}`, `${worst.toFixed(1)}:1`);
  }
  if (state === "sent") {
    await page.run(`void (document.querySelector(".pill").style.filter = "hue-rotate(120deg)")`);
    recoloured = await grey(page, await page.shot());
  }
}

/** The page is loaded 84 s into a take and no event ever comes: it asks. */
async function midRecording(page) {
  await show(page, "recording-long", "&mute");
  const said = await page.run(text);
  check((await page.run(STATE)) === "recording" && /^1:2\d$/.test(said), "load.mid_recording", said);
  // Until the new page is there, the old one still answers, and it is settled.
  await page.run("void (window.old = true)");
  await page.send("Page.reload");
  await page.until(`!window.old && ${SETTLED}`);
  check((await page.run(STATE)) === "recording", "reload.mid_recording");
}

async function motion(page) {
  await show(page, "recording");
  const moving = await page.run(BUSY);
  check(moving > 5, "motion.runs_while_recording", `${moving}`);
  const drawn = await page.run(`new Promise((done) => {
    const proto = CanvasRenderingContext2D.prototype, put = proto.putImageData;
    let n = 0;
    proto.putImageData = function (...a) { n++; return put.apply(this, a); };
    setTimeout(() => { proto.putImageData = put; done(n); }, 1000);
  })`);
  // It once drew every frame of the display, which doubled what the pill costs.
  check(drawn > 8 && drawn <= 33, "motion.at_most_30_frames_a_second", `${drawn}`);
  await page.run("window.pillEvent('hidden')");
  await page.until(`${STATE} === 'hidden'`);
  await sleep(400);
  const idle = await page.run(BUSY);
  check(idle === 0, "motion.none_while_hidden", `${idle}`);
}

/** The words of a take, through ten seconds of shouting. */
async function live(page) {
  await page.open(`${base}?pill=recording-live&backdrop=dark&loud`);
  await page.until("document.querySelector('.said')?.textContent");
  // One look a frame: the width of the pill, and how much of the newest words is outside the line.
  const seen = await page.run(`new Promise((done) => { const t0 = performance.now(), out = []; let last = "", since = 0;
    const look = () => { const now = performance.now(), said = document.querySelector(".said"), run = said.firstChild;
      if (run.textContent !== last) (last = run.textContent), (since = now);
      out.push([now - t0, document.querySelector(".pill").getBoundingClientRect().width, now - since, run.getBoundingClientRect().right - said.getBoundingClientRect().right]);
      now - t0 < 6000 ? requestAnimationFrame(look) : done(out); }; look(); })`);
  const widths = new Set(seen.filter(([t]) => t > 400).map(([, w]) => w.toFixed(1)));
  check(widths.size === 1, "words.the_pill_grows_once", [...widths].join(" "));
  const cut = Math.max(...seen.filter(([, , age]) => age > 250).map(([, , , out]) => out));
  check(cut <= 0, "words.never_cut_off", `${cut.toFixed(0)} px past the end of the line, 250 ms after they came`);
  const drawn = await page.run(`(async () => { const n = document.getAnimations().length; return n; })()`);
  check(drawn === 0, "words.move_with_the_light", `${drawn} animations of their own`);
  const gone = await page.run(`(async () => { const all = () => document.body.textContent; const had = /[a-z]{3}/.test(all());
    await window.pillEvent("writing"); await new Promise((r) => setTimeout(r, 1500)); return [had, all().trim()]; })()`);
  check(gone[0] && gone[1] === "", "words.gone_with_the_take", JSON.stringify(gone));
}

/** The lightest pixel behind the words moves with the light, so it is looked for in several pictures. */
async function liveContrast(page, nth) {
  await page.open(`${base}?pill=recording-live&backdrop=dark&loud`);
  await page.until("document.querySelector('.said')?.textContent");
  await sleep(1500 + nth * 1700);
  const worst = await contrast(page);
  check(worst >= 4.5, `contrast.words_over_a_shout_${nth}`, `${worst.toFixed(1)}:1`);
}

async function liveStill(page) {
  await page.media({ "prefers-reduced-motion": "reduce" });
  await page.open(`${base}?pill=recording-live&backdrop=dark`);
  await page.until("document.querySelector('.said')?.textContent");
  const seen = await page.run(`new Promise((done) => { const at = new Set(), said = new Set(), t0 = performance.now();
    const look = setInterval(() => { const run = document.querySelector(".said > span"); at.add(run.getBoundingClientRect().x); said.add(run.textContent);
      if (performance.now() - t0 > 5000) clearInterval(look), done([at.size, said.size, document.getAnimations().length]); }, 30); })`);
  check(seen[0] === 1 && seen[1] > 5 && seen[2] === 0, "reduced_motion.words_change_and_do_not_move", `${seen[1]} texts in ${seen[0]} place, ${seen[2]} animations`);
  keep("pill-recording-live-still", await page.shot());
}

async function still(page, state) {
  await page.media({ "prefers-reduced-motion": "reduce" });
  await show(page, state);
  const first = await page.shot();
  const busy = await page.run(BUSY);
  check(first === (await page.shot()) && busy === 0, `reduced_motion.${state}_stands_still`, `${busy}`);
  keep(`pill-${state}-still`, first);
}

const jobs = [
  ...Object.keys(WORDS).map((state) => (page) => look(page, state)),
  midRecording,
  motion,
  live,
  liveStill,
  ...[0, 1, 2, 3, 4].map((nth) => (page) => liveContrast(page, nth)),
  ...["recording", "writing", "sent"].map((state) => (page) => still(page, state)),
];
try {
  await Promise.all(
    Array.from({ length: TABS }, async () => {
      for (let job; (job = jobs.shift()); ) {
        const page = await browser.page(width, height);
        await job(page);
        if (page.errors.length) check(false, "no_page_errors", page.errors.join("; "));
        await page.close();
      }
    }),
  );
  const names = Object.keys(WORDS);
  const pairs = names
    .flatMap((a, i) => names.slice(i + 1).map((b) => [a, b, share(pictures.get(a), pictures.get(b))]))
    .sort((a, b) => a[2] - b[2]);
  const [a, b, least] = pairs[0];
  const alike = pairs.filter((p) => p[2] < SHARE).map((p) => `${p[0]} = ${p[1]} (${(p[2] * 100).toFixed(2)}%)`);
  check(!alike.length, "greyscale.every_state_differs", alike.length ? alike.join(", ") : `${pairs.length} pairs; closest ${a} and ${b}, ${(least * 100).toFixed(1)}% of pixels`);
  // The control: without it, a threshold too low would call a change of hue a change of picture.
  if (recoloured) {
    const hue = share(pictures.get("sent"), recoloured);
    check(hue < SHARE, "greyscale.colour_alone_does_not_count", `${(hue * 100).toFixed(2)}% of pixels`);
  }
} catch (e) {
  check(false, "ran_to_the_end", e.message);
} finally {
  await browser.close();
  await server.close();
}
console.log(failed ? `pill-check: ${failed} FAILED` : "pill-check: all passed");
process.exit(failed ? 1 : 0);
