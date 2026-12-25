#!/usr/bin/env node
// Every command, script, path, setting and environment variable the pages name exists, every link leads somewhere, and
// no page names a feature 2.0 took out. Reads files only: no network, no build. Run by scripts/check.sh.
// Each run first checks itself on broken sentences, so a rule that stopped working is noticed.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { basename, dirname, join, normalize } from "node:path/posix";
import { removedNames, removedWords } from "./removed.mjs";

process.chdir(execFileSync("git", ["rev-parse", "--show-toplevel"], { encoding: "utf8" }).trim());
const git = (...args) => execFileSync("git", args, { encoding: "utf8", maxBuffer: 64 << 20 });
const files = git("ls-files", "-co", "--exclude-standard").split("\n").filter((f) => f && existsSync(f));
const read = (f) => readFileSync(f, "utf8");

const SKILL = ".claude/skills/verify-voiceflow/";
/** Written for people outside the project: what the app says stands in double quotes, and claims need a source. */
const PUBLIC = ["README.md", "CONTRIBUTING.md", "CHANGELOG.md", "docs/README.md", "docs/architecture.md"];
const PAGES = [...PUBLIC, "AGENTS.md", "packaging/README.md", "app/src/DESIGN.md", ...files.filter((f) => f.startsWith(SKILL) && f.endsWith(".md"))];

const source = files.filter((f) => /\.(rs|tsx?|mjs|js|sh|py|ps1|yml|toml|json|plist|rules|desktop|html|css)$|\/vf-agent$/.test(f) && !/^docs\/|lock/.test(f));
const texts = new Map(source.map((f) => [f, read(f)]));
const under = (re) => [...texts].filter(([f]) => re.test(f)).map(([, t]) => t).join("\n");
const everything = under(/^(?!scripts\/lint-docs\.mjs)/);
const rust = under(/\.rs$/);
const variables = new Set(everything.match(/[A-Z][A-Z0-9]*(?:_[A-Z0-9]+)+/g));
const names = new Set(files.map((f) => basename(f)));
const folders = new Set(files.flatMap((f) => f.split("/").slice(0, -1).map((_, i, all) => all.slice(0, i + 1).join("/"))));
const packages = new Set([...texts].filter(([f]) => f.endsWith("Cargo.toml")).flatMap(([, t]) => /^\[package\]\s*\nname = "(.+)"/m.exec(t)?.[1] ?? []));
const features = new Set([...under(/Cargo\.toml$/).matchAll(/^\[features\]\n([\s\S]*?)(?=^\[)/gm)].flatMap((m) => [...m[1].matchAll(/^([\w-]+) =/gm)].map((n) => n[1])));
const scripts = JSON.parse(texts.get("app/package.json")).scripts;
const settings = new Set([...texts.get("crates/vf-core/src/settings.rs").matchAll(/^    pub (\w+):/gm)].map((m) => m[1]));
const cli = texts.get("app/src-tauri/src/cli.rs");
const dispatch = texts.get("app/src-tauri/src/e2e/mod.rs");
const events = under(/^app\/src-tauri\/src\//);
const agent = texts.get("scripts/vf-agent") ?? read("scripts/vf-agent");
const plain = (s) => s.replace(/[“”]/g, '"').replace(/’/g, "'").replace(/\\"/g, '"').replace(/\s+/g, " ");
const said = plain(under(/^(app\/(src|src-tauri|index|package)|crates\/[^/]+\/src|packaging)/));
const released = !/^## 2\.0\.0.*not released/im.test(read("CHANGELOG.md"));

const isGlob = (p) => /[*{]/.test(p);
const matcher = (p) =>
  new RegExp("^" + p.replace(/[.+^$()|[\]\\]/g, "\\$&").replace(/\{([^}]*)\}/g, (_, list) => `(${list.split(",").join("|")})`).replace(/\*+/g, "[^/]*") + "(/.*)?$");
function ignored(path) {
  try {
    execFileSync("git", ["check-ignore", "-q", path]);
    return true;
  } catch {
    return false;
  }
}
/** A tracked file or folder, a pattern that fits one, or something a build makes. */
function exists(path) {
  const p = normalize(path.replace(/<.*$/, "")).replace(/\/$/, "");
  if (isGlob(p)) return files.some((f) => matcher(p).test(f));
  return files.includes(p) || folders.has(p) || ignored(p) || ignored(`${p}/`);
}

const slug = (h) => h.replace(/<[^>]*>|`|\*\*/g, "").trim().toLowerCase().replace(/[^\p{L}\p{N} _-]/gu, "").replace(/ /g, "-");
const anchors = (text) => new Set([...[...text.matchAll(/^#+ (.*)$/gm)].map((m) => slug(m[1])), ...[...text.matchAll(/\bid="([^"]+)"/g)].map((m) => m[1])]);

/** Everything a command line gets wrong. `line`: one line of a code block, or one span. */
function command(line, bad) {
  for (const part of line.split(/&&|\|\||[;|]|\$\(/)) {
    const words = part.trim().split(/\s+/).map((w) => w.replace(/^["'(]+|["')]+$/g, ""));
    const after = (name) => words.flatMap((w, i) => (w === name && words[i + 1] ? [words[i + 1]] : []));
    const has = (w) => words.indexOf(w);
    if (has("pnpm") >= 0) {
      const rest = words.slice(has("pnpm") + 1).filter((w, i, all) => w !== "-C" && all[i - 1] !== "-C" && !w.startsWith("-"));
      const verb = rest[0] === "run" ? rest[1] : rest[0];
      if (verb && !["install", "exec"].includes(verb) && !Object.hasOwn(scripts, verb)) bad(`pnpm has no script "${verb}" in app/package.json`);
    }
    if (has("cargo") >= 0) {
      for (const p of after("-p")) if (!packages.has(p)) bad(`no crate "${p}"`);
      for (const e of after("--example")) if (!files.some((f) => f.endsWith(`/examples/${e}.rs`)) && !under(/Cargo\.toml$/).includes(`name = "${e}"`)) bad(`no example "${e}"`);
      for (const f of after("--features").flatMap((l) => l.split(","))) if (!features.has(f.split("/").pop())) bad(`no feature "${f}"`);
      if (words[has("cargo") + 1] === "test") {
        const values = ["-p", "--features", "--example", "--test"];
        const filter = words.slice(has("cargo") + 2).filter((w, i, all) => w && !w.startsWith("-") && !values.includes(all[i - 1]))[0];
        const last = filter?.split("::").filter(Boolean).pop();
        if (last && !new RegExp(`(fn|mod) \\w*${last}`).test(rust)) bad(`no test "${filter}"`);
      }
    }
    const script = words.findIndex((w) => /^(\.\/)?scripts\/[\w/.-]+$/.test(w));
    if (script >= 0 && exists(words[script])) {
      const file = words[script].replace(/^\.\//, "");
      const text = files.includes(file) ? read(file) : "";
      const rest = words.slice(script + 1);
      if (file === "scripts/vf-agent" && /^[a-z]+$/.test(rest[0] ?? "")) {
        if (!new RegExp(`^cmd_${rest[0]}\\(|^\\s*[\\w| ]*\\b${rest[0]}\\b[\\w| ]*\\)`, "m").test(agent)) bad(`vf-agent has no "${rest[0]}"`);
        if (rest[0] === "call" && /^[a-z]\w+$/.test(rest[1] ?? "") && !dispatch.includes(`"${rest[1]}" =>`)) bad(`vf-agent call has no command "${rest[1]}"`);
        if (rest[0] === "wait" && /^[A-Z]\w+$/.test(rest[1] ?? "") && !events.includes(rest[1])) bad(`no event "${rest[1]}"`);
      } else for (const w of rest) if (/^--[a-z][\w-]*$/.test(w) && !text.includes(w)) bad(`${file} has no option ${w}`);
    }
    if (words[0] === "voiceflow" && /^[a-z][\w-]*$/.test(words[1] ?? "") && !cli.includes(`["${words[1]}"`)) bad(`voiceflow has no command "${words[1]}"`);
  }
}

function lint(page, text) {
  const errors = [];
  const open = PUBLIC.includes(page);
  let line = 0;
  const bad = (what) => errors.push(`${page}:${line}: ${what}`);
  const at = (index) => text.slice(0, index).split("\n").length;

  const spans = [];
  const prose = text.replace(/^(```+)[^\n]*\n([\s\S]*?)^\1\s*$|(`+)([\s\S]+?)\3(?!`)/gm, (all, _f, block, _t, span, index) => {
    if (block !== undefined) block.split("\n").forEach((l, i) => l.trim() && spans.push([at(index) + 1 + i, l.replace(/(^|\s)#( .*)?$/, "")]));
    else spans.push([at(index), span]);
    return all.replace(/[^\n]/g, " ");
  });

  for (const [n, code] of spans) {
    line = n;
    command(code, bad);
    for (const [path] of code.matchAll(/(?<![\w/~$.}@-])(?:\.\/)?(scripts|app|crates|docs|packaging|bench|media|\.github|\.claude)\/[\w@.{}*<>,/-]*/g)) {
      const p = path.replace(/[.,:]+$/, "");
      if (!exists(p) && !exists(join(dirname(page), p))) bad(`no such path: ${p}`);
    }
    for (const [file] of code.matchAll(/(?<![\w/.$}*>@-])[A-Za-z][\w-]*\.(rs|tsx?|mjs|sh|py|ps1|yml|toml|html|md|json|jsonl|plist|rules|desktop|sock|log)\b(?![/\w-])/g)) {
      const own = new RegExp(`\\$\\w+(/[\\w-]+)*/${file.replace(/\./g, "\\.")}`).test(text);
      if (!names.has(file) && !everything.includes(file) && !own) bad(`no such file: ${file}`);
    }
    for (const [v] of code.matchAll(/(?<![\w%-])[A-Z][A-Z0-9]*(_[A-Z0-9]+)+(?!\w)/g)) if (!variables.has(v) && !v.startsWith("CARGO_")) bad(`nothing reads the variable ${v}`);
    for (const m of code.matchAll(/(?<![\w./-])(general|hotkeys|audio|stt|text|output|ui|history|meetings)\.([a-z_]+)(?:\.([a-z_]+))?(?![\w/])/g)) {
      if (/^(rs|tsx?|md|json|wav)$/.test(m[2])) continue;
      for (const field of [m[2], m[3]].filter(Boolean)) if (!settings.has(field)) bad(`no such setting: ${m[0]}`);
    }
    if (/(^|[\s"'=:(])\/(home|data|Users)\/[\w-]/.test(code)) bad(`a path that only one computer has: ${code.trim().slice(0, 80)}`);
  }

  prose.split("\n").forEach((l, i) => {
    line = i + 1;
    if (page !== "CHANGELOG.md" && removedWords.test(l)) bad(`2.0 has no "${removedWords.exec(l)[0]}"`);
    if (!open) return;
    if (/[—–]/.test(l)) bad("a long dash");
    const claim = /\b(beats?|best|fastest|faster than|better than|more accurate|most accurate|state.of.the.art)\b/i.exec(l);
    if (claim) bad(`a claim nobody measured: "${claim[0]}"`);
  });
  // What the app says or calls something. Links and pictures have quotes of their own.
  if (open) {
    const quiet = prose.replace(/<[^>]*>|\]\([^)]*\)/g, (s) => s.replace(/[^\n]/g, " "));
    for (const m of quiet.matchAll(/"([^"]+)"/g)) {
      line = at(m.index);
      if (!said.includes(plain(m[1]).replace(/[.,]$/, ""))) bad(`the app never says "${plain(m[1])}"`);
    }
  }
  line = 0;
  if (page !== "CHANGELOG.md") for (const [n, code] of spans) if (removedNames.test(code) || removedWords.test(code)) (line = n), bad(`2.0 removed this: ${code.trim().slice(0, 60)}`);

  const targets = [...prose.matchAll(/\]\(([^)\s]+)\)|\b(?:href|src|srcset)="([^"\s]+)[^"]*"/g)];
  for (const m of targets) {
    line = at(m.index);
    const to = m[1] ?? m[2];
    if (/^https?:/.test(to)) {
      if (!released && /releases\/(tag|download)\/v2/.test(to)) bad(`2.0 is not released, so this leads nowhere: ${to}`);
      continue;
    }
    if (/^mailto:/.test(to)) continue;
    const [file, anchor] = to.split("#");
    const path = file ? normalize(join(dirname(page), file)).replace(/\/$/, "") : page;
    if (file && !files.includes(path) && !folders.has(path)) bad(`dead link: ${to}`);
    else if (anchor && path.endsWith(".md") && !anchors(file ? read(path) : text).has(anchor)) bad(`no such heading: ${to}`);
  }
  return errors;
}

// Each of these is wrong in one way, and the text after the arrow has to be in what the linter says.
const BROKEN = [
  ["Run `scripts/no-such.sh`.", "no such path"],
  ["Run `scripts/check.sh --quick`.", "no option --quick"],
  ["```bash\npnpm -C app start\n```", 'no script "start"'],
  ["Run `cargo test -p vf-nothing`.", "no crate"],
  ["Run `cargo test -p vf-core no_such_test`.", "no test"],
  ["Run `cargo run -p vf-audio --example nothing`.", "no example"],
  ["Build with `cargo build --features cuddles`.", "no feature"],
  ["Run `scripts/vf-agent fly`.", 'vf-agent has no "fly"'],
  ["Run `scripts/vf-agent call no_such_command`.", "no command"],
  ["Run `voiceflow fly`.", 'voiceflow has no command "fly"'],
  ["See `nothing_here.rs`.", "no such file"],
  ["Set `VOICEFLOW_NO_SUCH=1`.", "nothing reads"],
  ["Set `audio.no_such`.", "no such setting"],
  ["Copy `/home/someone/model.gguf`.", "only one computer"],
  ["See [this](docs/nothing.md).", "dead link"],
  ["See [this](#nothing).", "no such heading"],
  ['<img src="media/nothing.png">', "dead link"],
  ["It has a command mode.", "2.0 has no"],
  ["Set `hotkeys.command`.", "2.0 removed this"],
  ['Turn on "Fly me to the moon".', "the app never says"],
  ["It is the best.", "nobody measured"],
  ["Fast \u2014 very.", "long dash"],
];
for (const [text, expected] of BROKEN) {
  const found = lint("README.md", `${text}\n`);
  if (!found.some((e) => e.includes(expected))) {
    console.error(`lint-docs: the rule for ${JSON.stringify(text)} is broken: expected "${expected}", got ${JSON.stringify(found)}`);
    process.exit(2);
  }
}
const sound = lint("README.md", "Run `scripts/check.sh --fast`, then `pnpm -C app tauri dev`. Turn on \"Stay offline\" (`general.offline`). See [this](LICENSE).\n");
if (sound.length) {
  console.error(`lint-docs: a sound sentence was refused: ${sound.join("; ")}`);
  process.exit(2);
}

/** The README may say that updates are off only while there is no signing key, and must say what is sent once there is one. */
const updatesLie = (readme, key) => readme.includes("does not look for new versions") !== key.startsWith("No key yet");
if (!updatesLie("", "No key yet.") || !updatesLie("It does not look for new versions", "RWQ") || updatesLie("", "RWQ")) {
  console.error("lint-docs: the rule for updates is broken");
  process.exit(2);
}

const errors = PAGES.flatMap((p) => (existsSync(p) ? lint(p, read(p)) : [`${p}: the page is missing`]));
if (existsSync("README.md") && updatesLie(read("README.md"), read("crates/vf-update/update-key.pub")))
  errors.push("README.md: what it says about updates does not fit crates/vf-update/update-key.pub");
if (errors.length) {
  console.error(errors.join("\n"));
  console.error(`\nlint-docs: ${errors.length} problem(s)`);
  process.exit(1);
}
console.log(`lint-docs: ok (${PAGES.length} pages)`);
