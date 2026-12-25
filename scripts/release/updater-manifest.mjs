#!/usr/bin/env node
// Makes the list of releases that the app reads, and says how many people get what is in it.
//   updater-manifest.mjs release DIR VERSION BASE_URL      prints what is signed: the version, and size, SHA-256 and
//                                                          address of every package in DIR
//   updater-manifest.mjs list RELEASE SIGNATURE KEY        prints the list, at 0 percent
//   updater-manifest.mjs rollout LIST PERCENT KEY [NOW]    prints it at PERCENT. NOW is the list people get today.
//
// SIGNATURE is what `tauri signer sign RELEASE` wrote, KEY is crates/vf-update/update-key.pub. The app compares the
// percentage with a number it drew itself and never sends. The percentage is not signed, so changing it needs no key: the
// most that a stranger who can write to the server can do is choose how many people get a real release.
import { createHash, createPublicKey, verify } from "node:crypto";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const PACKAGES = [
  [/\.AppImage$/, "linux-x86_64-appimage"],
  [/\.deb$/, "linux-x86_64-deb"],
  [/\.rpm$/, "linux-x86_64-rpm"],
  [/x64-setup\.exe$/, "windows-x86_64-nsis"],
  [/aarch64\.app\.tar\.gz$/, "darwin-aarch64-app"],
  [/x86_64\.app\.tar\.gz$/, "darwin-x86_64-app"],
];
const STEPS = [5, 25, 100];
const VERSION = /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?$/;

function release([dir, version, baseUrl]) {
  if (!VERSION.test(version)) throw new Error(`${version} is not a version`);
  const names = readdirSync(dir);
  const files = {};
  for (const [pattern, key] of PACKAGES) {
    const hits = names.filter((f) => pattern.test(f));
    if (!hits.length && key.startsWith("darwin")) continue; // the macOS build is optional
    if (hits.length !== 1) throw new Error(`expected one file matching ${pattern} in ${dir}, found ${hits.length}`);
    const bytes = readFileSync(join(dir, hits[0]));
    if (!bytes.length) throw new Error(`${hits[0]} is empty`);
    files[key] = { url: `${baseUrl}/${encodeURIComponent(hits[0])}`, sha256: createHash("sha256").update(bytes).digest("hex"), size: bytes.length };
  }
  return { version, files };
}

/** Throws unless `signature` is `key`'s, of `text`. The format is minisign's, with base64 around the whole file. */
function mustBeSigned(text, signature, key) {
  const lines = (s) => Buffer.from(s.trim(), "base64").toString().split("\n");
  const raw = Buffer.from(lines(key)[1] ?? "", "base64");
  if (raw.length !== 42) throw new Error("crates/vf-update/update-key.pub has no key: packaging/README.md, step 2");
  const [, sig64, comment, all64] = lines(signature);
  const sig = Buffer.from(sig64 ?? "", "base64");
  const ed25519 = createPublicKey({ key: { kty: "OKP", crv: "Ed25519", x: raw.subarray(10).toString("base64url") }, format: "jwk" });
  const good =
    sig.length === 74 &&
    sig.subarray(0, 2).toString() === "ED" &&
    sig.subarray(2, 10).equals(raw.subarray(2, 10)) &&
    verify(null, createHash("blake2b512").update(text).digest(), ed25519, sig.subarray(10)) &&
    verify(null, Buffer.concat([sig.subarray(10), Buffer.from((comment ?? "").replace(/^trusted comment: /, ""))]), ed25519, Buffer.from(all64 ?? "", "base64"));
  if (!good) throw new Error("the signature is not from the key in crates/vf-update/update-key.pub, so every copy would refuse this release");
}

function list([releaseFile, signatureFile, keyFile]) {
  const text = readFileSync(releaseFile, "utf8");
  const signature = readFileSync(signatureFile, "utf8").trim();
  mustBeSigned(text, signature, readFileSync(keyFile, "utf8"));
  return { release: text, signature, rollout: { percent: 0 } };
}

/** -1, 0 or 1, as the app compares versions. */
function compare(a, b) {
  const [x, y] = [a, b].map((v) => VERSION.exec(v));
  for (const i of [1, 2, 3]) if (x[i] !== y[i]) return Math.sign(x[i] - y[i]);
  if (!x[4] || !y[4]) return x[4] === y[4] ? 0 : x[4] ? -1 : 1;
  const [p, q] = [x[4].split("."), y[4].split(".")];
  for (let i = 0; i < Math.max(p.length, q.length); i++) {
    if (p[i] === q[i]) continue;
    if (p[i] === undefined || q[i] === undefined) return p[i] === undefined ? -1 : 1;
    const [n, m] = [p[i], q[i]].map((s) => /^\d+$/.test(s));
    if (n && m) return Math.sign(p[i] - q[i]);
    if (n !== m) return n ? -1 : 1;
    return p[i] < q[i] ? -1 : 1;
  }
  return 0;
}

function rollout([file, percentText, keyFile, nowFile]) {
  const percent = Number(percentText);
  if (percent !== 0 && !STEPS.includes(percent)) throw new Error(`percent is 0, ${STEPS.join(", ")}, not ${percentText}`);
  const next = JSON.parse(readFileSync(file, "utf8"));
  if (typeof next.release !== "string" || typeof next.signature !== "string") throw new Error(`${file} is not a list of releases`);
  const { release, signature } = next;
  // Stopping has to work whatever is wrong with the list.
  if (percent === 0) return { release, signature, rollout: { percent } };

  mustBeSigned(release, signature, readFileSync(keyFile, "utf8"));
  const { version } = JSON.parse(release);
  const today = nowFile && existsSync(nowFile) ? JSON.parse(readFileSync(nowFile, "utf8")) : null;
  const old = today && JSON.parse(today.release).version;
  if (old && compare(version, old) < 0) throw new Error(`people were already offered ${old}, so every copy would refuse ${version}. Tag the old code as a higher version`);
  // One step at a time, so that a bad release reaches a few. After a stop the fix may go to everyone at once.
  const stopped = today?.rollout.percent === 0;
  const reached = old === version ? today.rollout.percent : 0;
  const step = STEPS.find((s) => s > reached) ?? 100;
  if (!stopped && percent > step) throw new Error(`${version} is at ${reached} percent. The next step is ${step}, not ${percent}`);
  return { release, signature, rollout: { percent } };
}

const commands = { release, list, rollout };
const [cmd, ...args] = process.argv.slice(2);
if (!Object.hasOwn(commands, cmd ?? "") || args.length < 3 - (cmd === "rollout" && args[1] === "0")) {
  console.error("usage: updater-manifest.mjs release DIR VERSION BASE_URL | list RELEASE SIGNATURE KEY | rollout LIST PERCENT KEY [NOW]");
  process.exit(2);
}
try {
  console.log(JSON.stringify(commands[cmd](args)));
} catch (e) {
  console.error(`updater-manifest: ${e.message}`);
  process.exit(1);
}
