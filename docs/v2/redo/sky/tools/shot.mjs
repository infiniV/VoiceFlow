// Headless screenshots. usage: node shot.mjs <root dir> <jobs.json> <out dir>
// job: {name, path, w, h, dark, dpr, wait, full, js, reduced, bg}
import { createRequire } from "node:module";
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
const require = createRequire(process.env.PLAYWRIGHT_DIR + "/");
const { chromium } = require("playwright");
const [root, jobsFile, out] = process.argv.slice(2);
const jobs = JSON.parse(fs.readFileSync(jobsFile, "utf8"));
fs.mkdirSync(out, { recursive: true });
const types = { ".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript", ".css": "text/css", ".json": "application/json", ".svg": "image/svg+xml", ".png": "image/png", ".woff2": "font/woff2", ".wav": "audio/wav" };
const srv = http.createServer((q, r) => {
  const f = path.join(root, decodeURIComponent(new URL(q.url, "http://x").pathname));
  fs.readFile(f, (e, b) => (e ? r.writeHead(404).end() : r.writeHead(200, { "content-type": types[path.extname(f)] ?? "application/octet-stream" }).end(b)));
});
await new Promise((r) => srv.listen(0, "127.0.0.1", r));
const base = `http://127.0.0.1:${srv.address().port}/`;
const b = await chromium.launch({ executablePath: process.env.HOME + "/.cache/ms-playwright/chromium_headless_shell-1248/chrome-headless-shell-linux64/chrome-headless-shell", args: ["--disable-gpu", "--mute-audio"] });
let bad = 0;
for (const j of jobs) {
  const ctx = await b.newContext({ viewport: { width: j.w ?? 1120, height: j.h ?? 760 }, deviceScaleFactor: j.dpr ?? 1, colorScheme: j.dark ? "dark" : "light", reducedMotion: j.reduced ? "reduce" : "no-preference" });
  const p = await ctx.newPage();
  p.on("pageerror", (e) => { bad++; console.log(j.name, "PAGEERROR", e.message); });
  p.on("console", (m) => m.type() === "error" && (bad++, console.log(j.name, "CONSOLE", m.text())));
  await p.goto(base + j.path);
  await p.evaluate(() => document.fonts.ready);
  await p.waitForTimeout(j.wait ?? 500);
  if (j.js) { const v = await p.evaluate(j.js); if (v !== undefined && v !== null) console.log(j.name, JSON.stringify(v)); await p.waitForTimeout(j.after ?? 250); }
  await p.screenshot({ path: path.join(out, j.name + ".png"), fullPage: !!j.full });
  await ctx.close();
}
await b.close(); srv.close();
console.log(`${jobs.length} shots, ${bad} page errors`);
