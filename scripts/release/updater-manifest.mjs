#!/usr/bin/env node
// Builds the updater manifest from a directory of signed packages, and sets its rollout percentage.
//   updater-manifest.mjs build DIR VERSION NOTES_FILE BASE_URL     prints the manifest
//   updater-manifest.mjs rollout MANIFEST PERCENT                  prints it with `rollout.percent` set
//
// `rollout` is ours, not Tauri's: the app reads it from `Update::raw_json` and compares it with a bucket it computes
// from a random number stored on that computer. The number never leaves the computer.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const PLATFORMS = [
  [/\.AppImage$/, ["linux-x86_64-appimage"]],
  [/\.deb$/, ["linux-x86_64-deb"]],
  [/\.rpm$/, ["linux-x86_64-rpm"]],
  [/x64-setup\.exe$/, ["windows-x86_64-nsis"]],
  [/aarch64\.app\.tar\.gz$/, ["darwin-aarch64-app"]],
  [/x86_64\.app\.tar\.gz$/, ["darwin-x86_64-app"]],
];

const [cmd, ...args] = process.argv.slice(2);

function build([dir, version, notesFile, baseUrl]) {
  const files = readdirSync(dir);
  const platforms = {};
  for (const [pattern, keys] of PLATFORMS) {
    const hits = files.filter((f) => pattern.test(f));
    if (!hits.length && keys[0].startsWith("darwin")) continue; // the macOS beta is optional
    if (hits.length !== 1) throw new Error(`expected one file matching ${pattern} in ${dir}, found ${hits.length}`);
    const signature = readFileSync(join(dir, `${hits[0]}.sig`), "utf8").trim();
    for (const key of keys) platforms[key] = { signature, url: `${baseUrl}/${encodeURIComponent(hits[0])}` };
  }
  return {
    version,
    notes: readFileSync(notesFile, "utf8").trim(),
    pub_date: new Date().toISOString(),
    platforms,
    rollout: { percent: 0 },
  };
}

function rollout([file, percentText]) {
  const percent = Number(percentText);
  if (!Number.isInteger(percent) || percent < 0 || percent > 100) throw new Error(`percent must be 0-100, got ${percentText}`);
  const manifest = JSON.parse(readFileSync(file, "utf8"));
  if (!manifest.version || !Object.keys(manifest.platforms ?? {}).length) throw new Error(`${file} is not a manifest`);
  return { ...manifest, rollout: { percent } };
}

const commands = { build, rollout };
if (!commands[cmd]) {
  console.error("usage: updater-manifest.mjs build DIR VERSION NOTES BASE_URL | rollout MANIFEST PERCENT");
  process.exit(2);
}
console.log(JSON.stringify(commands[cmd](args), null, 2));
