#!/usr/bin/env node
// Writes the licence texts of everything inside the Linux packages: Rust crates, the speech runtime, npm packages, fonts,
// the word list.
//   scripts/release/licenses.mjs OUT
// Fails on a licence nobody has agreed to. Needs the crates (`cargo fetch`) and app/node_modules.
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "../..");
const out = process.argv[2];
if (!out) {
  console.error("usage: licenses.mjs OUT");
  process.exit(2);
}
const ACCEPTED = new Set([
  "0BSD", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause", "CC0-1.0", "ISC", "MIT",
  "MIT-0", "MPL-2.0", "OFL-1.1", "Unicode-3.0", "Unlicense", "Zlib",
]);
const run = (cmd, args) => execFileSync(cmd, args, { cwd: root, encoding: "utf8", maxBuffer: 256 << 20 });

// SPDX: AND binds tighter than OR; crates also write "MIT/Apache-2.0" for OR.
function accepted(expression) {
  const tokens = expression.replaceAll("/", " OR ").match(/\(|\)|[^\s()]+/g) ?? [];
  let i = 0;
  const atom = () => {
    if (tokens[i] === "(") {
      i++;
      const v = or();
      i++;
      return v;
    }
    let id = tokens[i++];
    if (tokens[i] === "WITH") id += ` WITH ${tokens[(i += 2) - 1]}`;
    return ACCEPTED.has(id);
  };
  const chain = (next, op, join2) => () => {
    let v = next();
    while (tokens[i] === op) {
      i++;
      v = join2(next(), v);
    }
    return v;
  };
  const and = chain(atom, "AND", (a, b) => a && b);
  const or = chain(and, "OR", (a, b) => a || b);
  return or();
}

function licenceFiles(dir, depth = 5) {
  const hits = [];
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    if (e.isDirectory() && depth > 0 && !["node_modules", "tests", "bindings", "scripts"].includes(e.name)) {
      hits.push(...licenceFiles(join(dir, e.name), depth - 1));
    } else if (e.isFile() && /^(licen[cs]e|copying|copyright|notice|unlicense|third-party-licenses)([-_.].*)?$/i.test(e.name)) {
      if (!/\.(rs|js|ts|json|html|py)$/.test(e.name)) hits.push(join(dir, e.name));
    }
  }
  return hits.sort();
}

// Crates that end up in the program: reachable from the app without its build- and dev-dependencies.
const meta = JSON.parse(run("cargo", ["metadata", "--format-version", "1", "--locked", "--filter-platform",
  "x86_64-unknown-linux-gnu", "--features", "voiceflow/layer-shell,voiceflow/vulkan"]));
const byId = new Map(meta.packages.map((p) => [p.id, p]));
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
const reached = new Set();
const queue = [meta.packages.find((p) => p.name === "voiceflow").id];
while (queue.length) {
  const id = queue.pop();
  if (reached.has(id)) continue;
  reached.add(id);
  for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) queue.push(d.pkg);
}
const parts = [...reached]
  .map((id) => byId.get(id))
  .filter((p) => p.source) // our own crates are covered by LICENSE
  .map((p) => ({ name: p.name, version: p.version, license: p.license, url: p.repository, by: p.authors.map((a) => a.replace(/\s*<[^>]*>/, "")).join(", "), dir: dirname(p.manifest_path) }));

for (const list of Object.values(JSON.parse(run("pnpm", ["-C", "app", "licenses", "list", "--prod", "--json"])))) {
  for (const p of list) {
    p.paths.forEach((dir, i) => parts.push({ name: p.name, version: p.versions[i], license: p.license, url: p.homepage, by: p.author, dir }));
  }
}
parts.sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));

const refused = parts.filter((p) => !p.license || !accepted(p.license));
if (refused.length) {
  console.error(refused.map((p) => `licenses: ${p.name} ${p.version} has licence "${p.license}", which nobody has agreed to`).join("\n"));
  process.exit(1);
}

const texts = new Map(); // text -> packages it belongs to
// Compiled into vf-text, and no package manager knows it.
texts.set(readFileSync(join(root, "crates/vf-text/words/LICENSE.txt"), "utf8").trim(), new Set(["SCOWL word lists 2020.12.07"]));
// So are the hotkey protocols, whose notices are inside the files.
for (const f of ["vicinae-hotkey-v1", "xx-hotkey-v1"]) {
  const notice = readFileSync(join(root, `crates/vf-input/protocols/${f}.xml`), "utf8").match(/<copyright>([^]*?)<\/copyright>/);
  if (!notice) throw new Error(`${f}.xml has no copyright notice`);
  const text = notice[1].replace(/^ {4}/gm, "").trim();
  texts.set(text, (texts.get(text) ?? new Set()).add(`Wayland protocol ${f}`));
}
const without = [];
for (const p of parts) {
  const label = `${p.name} ${p.version}`;
  const found = existsSync(p.dir) ? licenceFiles(p.dir) : [];
  if (!found.length) without.push(p);
  for (const f of found) {
    const text = readFileSync(f, "utf8").replaceAll("\r\n", "\n").trim();
    if (!texts.has(text)) texts.set(text, new Set());
    texts.get(text).add(relative(p.dir, f).includes("/") ? `${label} (${relative(p.dir, f)})` : label);
  }
}
const rule = "=".repeat(100);
const lines = [
  "VoiceFlow contains the software and fonts below. Each belongs to its authors and is used under the licence shown.",
  "VoiceFlow's own licence is in the file `copyright` next to this one.",
  "",
  ...parts.map((p) => `${p.name} ${p.version}  ${p.license}  ${p.url ?? ""}`.trimEnd()),
];
if (without.length) {
  lines.push("", "These publish no licence file; their package data names the licence and the authors. The licence text is further down:", "");
  lines.push(...without.map((p) => `${p.name} ${p.version}  ${p.license}  ${p.by || "authors not named"}`));
}
for (const [text, users] of texts) lines.push("", rule, [...users].join("\n"), rule, "", text);
writeFileSync(out, `${lines.join("\n")}\n`);
console.log(`licenses: ${parts.length} packages, ${texts.size} texts, ${without.length} without a file`);
