// A headless Chromium over the DevTools protocol, for checks that need real pixels. No dependency: Node has WebSocket.
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, rmSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";

function find() {
  const cached = join(homedir(), ".cache/ms-playwright");
  const builds = existsSync(cached) ? readdirSync(cached).filter((d) => d.startsWith("chromium_headless_shell-")).sort().reverse() : [];
  const onPath = ["chromium", "chromium-browser", "google-chrome", "google-chrome-stable"].flatMap((n) =>
    (process.env.PATH ?? "").split(":").map((d) => join(d, n)),
  );
  const all = [process.env.VF_CHROMIUM, ...builds.map((b) => join(cached, b, "chrome-headless-shell-linux64/chrome-headless-shell")), ...onPath];
  const found = all.find((p) => p && existsSync(p));
  if (!found) throw new Error("no Chromium found: install chromium, or set VF_CHROMIUM to its path");
  return found;
}

/** Starts Chromium with its own profile. `close` stops that process only and deletes the profile. */
export async function launch() {
  const path = find();
  const profile = mkdtempSync(join(tmpdir(), "vf-chromium-"));
  const child = spawn(
    path,
    ["--headless", "--disable-gpu", "--no-sandbox", "--mute-audio", "--hide-scrollbars", "--no-first-run", `--user-data-dir=${profile}`, "--remote-debugging-port=0", "about:blank"],
    { stdio: ["ignore", "ignore", "pipe"] },
  );
  // A script that throws before `close` must not leave a browser behind.
  process.once("exit", () => child.kill());
  const exited = new Promise((r) => child.once("exit", r));
  const endpoint = await new Promise((ok, bad) => {
    let err = "";
    const late = setTimeout(() => bad(new Error(`Chromium did not start: ${err.slice(-400)}`)), 20_000);
    child.stderr.on("data", (d) => {
      err += d;
      const url = /DevTools listening on (ws:\S+)/.exec(err)?.[1];
      if (url) ok(url), clearTimeout(late);
    });
    child.once("exit", (code) => bad(new Error(`Chromium exited with ${code}: ${err.slice(-400)}`)));
  });
  const http = `http://${new URL(endpoint).host}`;

  async function page(width, height, scale = 2) {
    const target = await (await fetch(`${http}/json/new?about:blank`, { method: "PUT" })).json();
    const ws = new WebSocket(target.webSocketDebuggerUrl);
    await new Promise((r) => ws.addEventListener("open", r, { once: true }));
    let id = 0;
    const waiting = new Map();
    const errors = [];
    const heard = new Map();
    ws.addEventListener("message", ({ data }) => {
      const m = JSON.parse(data);
      if (m.id) {
        const [ok, bad] = waiting.get(m.id);
        waiting.delete(m.id);
        if (m.error) bad(new Error(m.error.message));
        else ok(m.result);
      } else if (heard.has(m.method)) heard.get(m.method)(m.params);
      else if (m.method === "Runtime.exceptionThrown") errors.push(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text);
    });
    const send = (method, params = {}) =>
      new Promise((ok, bad) => {
        waiting.set(++id, [ok, bad]);
        ws.send(JSON.stringify({ id, method, params }));
      });
    await send("Runtime.enable");
    await send("Page.enable");
    await send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: scale, mobile: false });
    const run = async (expression) => {
      const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
      if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
      return r.result.value;
    };
    return {
      send,
      /** Calls `f` for every event of that name. */
      on: (method, f) => heard.set(method, f),
      errors,
      run,
      /** `media`: { "prefers-reduced-motion": "reduce", ... } */
      media: (media) => send("Emulation.setEmulatedMedia", { features: Object.entries(media).map(([name, value]) => ({ name, value })) }),
      open: (url) => send("Page.navigate", { url }),
      /** Waits until `expression` is true in the page. */
      async until(expression, ms = 15_000) {
        const end = Date.now() + ms;
        while (!(await run(`Boolean(${expression})`).catch(() => false))) {
          if (Date.now() > end) throw new Error(`waited ${ms} ms for: ${expression}${errors.length ? `\npage errors: ${errors.join("\n")}` : ""}`);
          await new Promise((r) => setTimeout(r, 30));
        }
      },
      /** `clip`: { x, y, width, height } in page pixels, or the whole window. */
      shot: async (clip) => (await send("Page.captureScreenshot", { format: "png", ...(clip && { clip: { ...clip, scale: 1 } }) })).data,
      /** JPEGs of the page at an even `rate` while `during` runs. The page only sends one when something changed. */
      async film(rate, during) {
        const frames = [];
        heard.set("Page.screencastFrame", ({ data, metadata, sessionId }) => {
          frames.push([metadata.timestamp, Buffer.from(data, "base64")]);
          void send("Page.screencastFrameAck", { sessionId });
        });
        await send("Page.startScreencast", { format: "jpeg", quality: 96 });
        await during();
        const to = Date.now() / 1000;
        await send("Page.stopScreencast");
        const from = frames[0][0];
        let at = 0;
        return Array.from({ length: Math.ceil((to - from) * rate) }, (_, i) => {
          while (at + 1 < frames.length && frames[at + 1][0] <= from + i / rate) at++;
          return frames[at][1];
        });
      },
      close: () => fetch(`${http}/json/close/${target.id}`).then(() => ws.close()),
    };
  }
  return {
    pid: child.pid,
    path,
    page,
    async close() {
      child.kill();
      await exited;
      rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
    },
  };
}
