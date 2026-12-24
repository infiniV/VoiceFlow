/* Prototype screens in the Curtain direction. One file per screen in the folder sets <body data-screen>; ?state= picks a
   state and ?theme=dark|light forces a theme. Everything here is invented content. */
const Q = new URLSearchParams(location.search);
const S = Q.get("state") ?? "";
const media = matchMedia("(prefers-color-scheme: dark)");
const dark = () => (Q.get("theme") ? Q.get("theme") === "dark" : media.matches);
document.documentElement.classList.toggle("dark", dark());
const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
const L = VFAurora.levelsOf(VF_LEVELS);
const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => [...r.querySelectorAll(s)];
const app = $("#app");
const link = (f, state) => `${f}.html${state || Q.get("theme") ? "?" : ""}${[state && `state=${state}`, Q.get("theme") && `theme=${Q.get("theme")}`].filter(Boolean).join("&")}`;

let toastTimer;
function toast(text, undo, label = "Undo") {
  const t = $("#toast");
  t.innerHTML = `<span>${text}</span>${undo ? `<button>${label}</button>` : ""}`;
  t.hidden = false;
  if (undo) $("button", t).onclick = () => { undo(); t.hidden = true; };
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (t.hidden = true), undo ? 9000 : 2600);
}

function shell(page, html) {
  const nav = [["dictation", "Dictation"], ["meetings", "Meetings"], ["words", "Words"], ["settings", "Settings"]];
  app.innerHTML = `<header class="top"><a href="${link("dictation")}" aria-label="VoiceFlow, dictation"><img class="logo-l" src="light-logo.png" alt=""><img class="logo-d" src="dark-logo.png" alt=""></a>
    <nav aria-label="Main">${nav.map(([f, n]) => `<a href="${link(f)}" ${f === page ? 'aria-current="page"' : ""}>${n}</a>`).join("")}</nav></header>
    <main><div class="col">${html}</div></main>`;
}
const slice = (a, b) => L.slice(Math.round(a * L.length), Math.round(b * L.length));
// The latest dictation is the sky over the page: its loudness, as one wide ribbon.
const HERO = { h: 290, slope: 0.17, cy: 0.52, thin: 0.27, wide: 0.3, wave: 0.12, bend: 1.0, seed: 1.1, ends: false };
function print(canvas, levels, o = {}) {
  const w = canvas.parentElement.clientWidth;
  const a = VFAurora.create(canvas, { w, h: o.h ?? 58, palette: dark() ? "night" : "print", ...o });
  a.print(levels, o);
  return a;
}

/* ---------- Dictation ---------- */
const LONG = [
  [0, "The upload queue in parcel-tracker loses jobs when the laptop goes to sleep. I think the worker holds the lease in memory, so when it wakes up it believes it still owns the job, but the server has already given it to somebody else."],
  [31, "Before you change anything, write a test that fails. Start the worker, take one job, move the clock forward two minutes, and check that the job is picked up exactly once. Put it next to the other tests in queue_lease_test.go."],
  [64, "Then fix it by storing the lease expiry in the jobs table, not in the worker. Don't add a new dependency, and leave the retry logic in backoff.go alone. It's ugly, but it works and people rely on the timing."],
  [97, "When you're done, show me the test output and tell me what you were unsure about."],
];
const TAKES = [
  { at: "14:32", app: "Claude Code", dur: 108, paras: LONG },
  { at: "14:21", app: "Claude Code", dur: 47, text: "Look at the failing build first. It says the migration ran twice on the staging database, which should not be possible, because we take a lock before we start. Check whether the lock is released when the first run times out. If that's it, I want the smallest fix you can find, and a note in the changelog. If it's something else, stop and tell me what you found before you touch any code." },
  { at: "13:47", app: "Codex", dur: 9, text: "Rename pendingUploads to queuedUploads everywhere, including the tests, and run them." },
  { at: "13:05", app: "Slack", dur: 8, text: "Can we move the review to Thursday? I'd rather show you something that works." },
  { at: "11:40", app: "Claude Code", dur: 22, text: "That's close, but the error message still says “unknown error”. Say which file could not be read, and what the person should do about it." },
];
const YESTERDAY = [
  { at: "17:52", app: "Codex", dur: 14, text: "Write the release notes from the merged pull requests. Plain words, no more than ten lines." },
  { at: "16:20", app: "Firefox", dur: 5, text: "Best way to clean a burnt moka pot." },
];
const esc = (t) => t.replace(/&/g, "&amp;").replace(/</g, "&lt;");
const mark = (t, q) => (q ? t.replace(new RegExp("\\b" + q.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "gi"), (m) => `<mark>${m}</mark>`) : t);
const full = (t) => t.text ?? t.paras.map((p) => p[1]).join(" ");
const count = (t) => full(t).split(/\s+/).length;
const mmss = (s) => `${Math.floor(s / 60)}:${String(Math.round(s % 60)).padStart(2, "0")}`;
/** Loudness of a take, invented from the recorded level file, with a pause where each paragraph ends. */
const shape = (t, seed = 0) => Array.from({ length: 260 }, (_, i) => { const at = (i / 260) * t.dur; const pause = (t.paras ?? []).some(([s]) => s && at > s - 2.6 && at < s - 0.2); return pause ? 0 : L[(i * 3 + seed) % L.length]; });
function takeRow(t, i, q = "") {
  const words = count(t), long = words > 45 && !q;
  let text = full(t);
  if (q && words > 45) { const k = text.toLowerCase().indexOf(q.toLowerCase()), a = Math.max(0, text.lastIndexOf(" ", Math.max(0, k - 90))), b = text.indexOf(" ", k + 130); text = (a ? "…" : "") + text.slice(a, b < 0 ? undefined : b) + (b < 0 ? "" : "…"); }
  return `<li class="row" data-i="${i}"><time>${t.at}</time><div><p class="said ${long ? "clamp" : ""}">${mark(esc(text), q)}</p>
    <div class="foot"><span class="small soft">${t.app}, ${mmss(t.dur)}${long ? ` <button class="act more" data-do="all" aria-expanded="false">Show all ${words} words</button>` : ""}</span><span class="acts"><button class="act" data-do="copy">Copy</button><button class="act" data-do="play">Play</button><button class="act" data-do="fix">Fix</button><button class="act" data-do="del">Delete</button></span></div></div></li>`;
}
function lostRow(t) {
  return `<li class="row lost" data-i="lost"><time>${t.at}</time><div><p class="said"><b>${t.title}</b> ${t.why}</p><button class="print" data-do="play" aria-label="Play this recording, ${mmss(t.dur)}" style="height:34px"><canvas data-small></canvas></button>
    <div class="foot"><span class="small soft">${t.dur} seconds, kept until tomorrow ${t.at}</span><span class="acts on"><button class="act strong" data-do="redo">Try again</button><button class="act" data-do="play">Play</button><button class="act" data-do="del">Delete</button></span></div></div></li>`;
}
function dictation() {
  const first = S === "empty", takes = TAKES.map((t) => ({ ...t }));
  if (S === "short") takes.splice(0, 1);
  const head = `<h1 class="sr">Dictation</h1>`;
  const finder = `<input class="in find" type="search" aria-label="Find something you said" placeholder="Find something you said" value="${S === "search" ? "lease" : S === "nomatch" ? "zeppelin" : ""}">`;
  const setup = S === "setup" ? `<div class="note bad" role="alert"><h2>Your key stopped working</h2><p>Another program took <kbd>F9</kbd>. Dictation can't start until you pick a free key.</p><div class="acts"><a class="btn main abtn" href="${link("settings")}">Pick another key</a></div></div>` : "";
  if (first) return shell("dictation", `${head}<div class="empty"><p class="big">Nothing here yet.</p><p>Click into any text box, or your agent's prompt. Hold <kbd>F9</kbd>, talk, and let go. The words go in there, and a copy is kept here.</p><p class="small soft">For a long one, tap the key instead of holding it, and tap again when you're done.</p></div>`);
  if (S === "loading") return shell("dictation", `${head}<p class="soft" role="status">Opening your dictations…</p>`);
  if (S === "error") return shell("dictation", `${head}<div class="note bad" role="alert"><h2>Your dictations couldn't be opened</h2><p>The history file is damaged. Dictation still works, and new ones will be saved.</p><div class="acts"><button class="btn main" data-do="repair">Restore yesterday's backup</button><button class="act" data-do="copyerr">Copy the error</button></div></div>`), (app.onclick = (e) => { const d = e.target.dataset?.do; if (d) toast(d === "repair" ? "Restored. 214 dictations are back." : "Copied"); });
  shell("dictation", `${head}${setup}<div id="latest"></div><div class="dayrow"><h2 id="when">Earlier today</h2>${finder}</div><div id="list"></div>`);
  const list = $("#list"), latest = $("#latest"), t = takes[0];
  const paras = (x, retried) => x.paras ? x.paras.map(([s, p]) => `<div class="para"><button class="act num" data-do="from" data-s="${s}" aria-label="Play from ${mmss(s)}">${mmss(s)}</button><p>${esc(p)}</p></div>`).join("") : `<p class="big">${esc(x.text)}</p>`;
  const drawTop = (mode) => {
    const failed = mode === "failed" || mode === "retrying", where = `${t.app}, ${mmss(t.dur)}, ${count(t)} words`;
    const line = { failed: `<span class="alert">No text came back.</span> Your recording is safe, and kept until tomorrow 14:32.`, retrying: "Writing it down again…", retried: `Written on the second try, so it isn't pasted yet. ${count(t)} words.`, blocked: `<span class="alert">Not pasted. The terminal was closed.</span> Everything you said is here.` }[mode] ?? `Just now, in ${where}`;
    latest.innerHTML = `<article class="take" data-i="0" aria-label="Latest dictation"><p class="small soft" role="status">${line}</p>
      <button class="print" data-do="play" aria-label="Play this recording, ${mmss(t.dur)}"><canvas></canvas></button>
      ${failed ? `<div class="acts"><button class="btn main" data-do="redo" ${mode === "retrying" ? "disabled" : ""}>Try again</button><button class="btn" data-do="play">Play</button><button class="act" data-do="del">Delete</button></div>`
        : mode === "fix" ? `<textarea class="in read" rows="11" aria-label="Fix this dictation">${LONG.map((p) => p[1]).join("\n\n").replace("lease_test", "lease test").replace("backoff.go", "back off dot go")}</textarea><div class="acts" style="margin-top:12px"><button class="btn main" data-do="save">Save and copy</button><button class="btn" data-do="cancel">Cancel</button></div>`
        : `<div class="said">${paras(t)}</div><div class="acts"><button class="btn ${mode ? "main" : ""}" data-do="copy">Copy</button><button class="btn" data-do="fix">Fix a word</button><button class="act" data-do="del">Delete</button></div>`}</article>`;
    print($(".take canvas"), shape(t), HERO);
    if (mode === "fix") { const ta = $("textarea"), i = ta.value.indexOf("back off dot go"); ta.focus({ preventScroll: true }); ta.setSelectionRange(i, i + 15); }
  };
  const draw = (q) => {
    latest.hidden = !!q; $("#when").textContent = q ? "Found" : "Earlier today";
    const all = [...takes.map((x) => ({ ...x, d: "today" })), ...YESTERDAY.map((x) => ({ ...x, d: "yesterday" }))];
    if (q) {
      const hit = all.filter((x) => mark(full(x), q).includes("<mark>"));
      list.innerHTML = hit.length ? `<p class="sr" role="status">${hit.length} found</p><ol>${hit.map((x) => takeRow(x, all.indexOf(x), q)).join("")}</ol>` : `<div class="empty"><p class="big">No dictation contains “${esc(q)}”.</p><p>Try one word, or part of it.</p></div>`;
      return;
    }
    const lost = S === "unheard" ? lostRow({ at: "14:26", dur: 9, title: "Nothing heard.", why: "The microphone was silent. Is it muted?" }) : S === "failed" || S === "retrying" ? "" : "";
    list.innerHTML = `<ol>${lost}${takes.slice(1).map((x, i) => takeRow(x, i + 1)).join("")}</ol><h2 class="day">Yesterday</h2><ol>${YESTERDAY.map((x, i) => takeRow(x, i + 10)).join("")}</ol>`;
    $$("canvas[data-small]").forEach((c) => print(c, L.map(() => 0), { h: 34 }));
  };
  drawTop(["failed", "retrying", "retried", "blocked", "fix"].includes(S) ? S : "");
  const input = $(".find");
  draw(input.value.trim());
  input.oninput = () => draw(input.value.trim());
  addEventListener("keydown", (e) => { if ((e.ctrlKey && e.key === "f") || (e.key === "/" && !/INPUT|TEXTAREA/.test(document.activeElement.tagName))) { e.preventDefault(); input.focus(); } });
  if (S === "learned") toast("Write “queue_lease_test.go” from now on?", () => {}, "Yes, use it");
  latest.onclick = list.onclick = (e) => {
    const b = e.target.closest("[data-do]"); if (!b) return;
    const el = b.closest("[data-i]"), what = b.dataset.do, top = el.classList.contains("take");
    if (what === "copy") toast("Copied");
    if (what === "all") { const p = $(".said", el), open = p.classList.toggle("clamp"); b.setAttribute("aria-expanded", !open); b.textContent = open ? "Show all" : "Show less"; }
    if (what === "redo") { if (top) { drawTop("retrying"); setTimeout(() => drawTop("retried"), 1400); } else { const p = $(".said", el), old = p.innerHTML; p.textContent = "Listening again…"; setTimeout(() => (p.innerHTML = old), 1200); } }
    if (what === "del") { const next = el.nextSibling, par = el.parentNode; el.remove(); toast("Deleted", () => par.insertBefore(el, next)); }
    if (what === "play" || what === "from") play(el, t.dur, +(b.dataset.s ?? 0));
    if (what === "fix" && top) drawTop("fix");
    if (top && (what === "save" || what === "cancel")) { drawTop(""); if (what === "save") toast("Saved and copied. Write “backoff.go” from now on?", () => {}, "Yes, use it"); }
    if (what === "fix" && !top) {
      const p = $(".said", el), old = p.textContent, box = document.createElement("div");
      box.innerHTML = `<textarea class="in" rows="${Math.min(9, 2 + Math.ceil(old.length / 85))}" aria-label="Fix this dictation"></textarea><div class="acts" style="margin:10px 0 4px"><button class="btn main">Save and copy</button><button class="btn">Cancel</button></div>`;
      const ta = $("textarea", box), [save, cancel] = $$("button", box), foot = p.nextElementSibling; ta.value = old;
      p.replaceWith(box); foot.style.display = "none"; ta.focus();
      const done = (v) => { p.textContent = v; box.replaceWith(p); foot.style.display = ""; $("[data-do=fix]", el).focus(); };
      save.onclick = () => { const v = ta.value.trim() || old; done(v); toast(v === old ? "Nothing changed" : "Saved and copied"); };
      cancel.onclick = () => done(old);
      ta.onkeydown = (ev) => { if (ev.key === "Escape") done(old); if (ev.key === "Enter" && (ev.ctrlKey || ev.metaKey)) save.click(); };
    }
  };
}
let playing;
function play(el, dur, from) {
  const b = $(".print", el); if (!b) return toast("Playing");
  const was = $(".head-line", b); clearInterval(playing); was?.remove(); if (was && !from) return;
  const h = document.createElement("span"); h.className = "head-line"; b.append(h);
  const t0 = performance.now() - from * 1000, move = () => { const k = (performance.now() - t0) / 1000 / dur; if (k >= 1 || !h.isConnected) { clearInterval(playing); h.remove(); } else h.style.left = `${k * 100}%`; };
  move(); playing = setInterval(move, calm ? 500 : 60);
}

/* ---------- Words ---------- */
const WORDS = [["Grafana", "graph Anna"], ["Ilse", "Elsa"], ["Kubernetes", "Cooper Netties"], ["PostgreSQL", "post gress Q L"], ["pnpm", "P N P M"], ["Zürich", "Zurich"]];
function words() {
  const add = `<form id="add" class="opt" style="border:0;grid-template-columns:minmax(0,1fr) minmax(0,1fr) auto;gap:12px;padding:0 0 24px"><div><label for="w" class="small">Write it like this</label><input id="w" class="in" autocomplete="off" placeholder="Kubernetes"></div><div><label for="h" class="small">When I say (optional)</label><input id="h" class="in" autocomplete="off" placeholder="Cooper Netties"></div><button class="btn main" style="align-self:end">Add</button></form>`;
  if (S === "empty") return shell("words", `<h1 class="sr">Words</h1>${add}<div class="empty"><p class="big">No words yet.</p><p>Add names and terms VoiceFlow gets wrong. It also learns when you fix a dictation, and asks here before it uses anything.</p></div>`);
  shell("words", `<h1 class="sr">Words</h1>${add}
   <section id="ask" aria-label="To check"><h2 class="day" style="margin-top:16px">Is this right?</h2><ul class="rows" style="margin-top:-1px">
     <li><div><p><span class="t">backoff.go</span></p><p class="small soft">You changed “back off dot go” to this twice, in Claude Code.</p></div><div class="acts"><button class="btn" data-a="yes">Yes, use it</button><button class="act" data-a="no">No</button></div></li>
     <li><div><p><span class="t">Anneke</span></p><p class="small soft">You changed “Annika” to this once, in Thunderbird.</p></div><div class="acts"><button class="btn" data-a="yes">Yes, use it</button><button class="act" data-a="no">No</button></div></li></ul></section>
   <div class="dayrow" style="margin-top:40px"><h2>Your words</h2><input class="in find" type="search" aria-label="Find a word" placeholder="Find a word"></div><ul class="rows" id="words" style="margin-top:-1px"></ul>
   <h2 class="day">Names from your projects</h2><div class="opt" style="border:0"><span class="lab">Spell file names like the project does</span><span class="help">Say “queue lease test dot go” and get queue_lease_test.go. Reads the file list of the project you're working in, on this computer, and nothing inside the files.</span><span class="ctl">${sw("Spell file names like the project does", S !== "empty")}</span></div>`);
  const row = ([w, h]) => `<li><div><p class="t">${w}</p>${h ? `<p class="small soft">when it hears “${h}”</p>` : ""}</div><button class="act" data-rm>Remove</button></li>`;
  const draw = (q = "") => { const m = WORDS.filter((x) => x.join(" ").toLowerCase().includes(q.toLowerCase())); $("#words").innerHTML = m.length ? m.map(row).join("") : `<li><p class="soft">No word matches.</p></li>`; };
  draw();
  $(".find").oninput = (e) => draw(e.target.value.trim());
  $("#add").onsubmit = (e) => { e.preventDefault(); const w = $("#w").value.trim(); if (!w) return $("#w").focus(); WORDS.unshift([w, $("#h").value.trim()]); $("#w").value = $("#h").value = ""; draw(); toast(`Added “${w.replace(/</g, "&lt;")}”`); $("#w").focus(); };
  app.onclick = (e) => {
    const b = e.target.closest("[data-a],[data-rm]"); if (!b) return;
    const li = b.closest("li"), w = $(".t", li).textContent;
    if (b.dataset.a === "yes") { WORDS.unshift([w, ""]); WORDS.sort(); draw(); }
    const par = li.parentNode, next = li.nextSibling; li.remove(); if (!$$("#ask li").length) $("#ask").hidden = true;
    toast(b.dataset.a === "yes" ? `Added “${w}”` : b.dataset.a ? `Won't ask about “${w}” again` : "Removed", () => { par.insertBefore(li, next); $("#ask").hidden = !$$("#ask li").length; });
  };
}

/* ---------- Settings ---------- */
const sel = (label, opts, v = 0) => `<select class="in" aria-label="${label}">${opts.map((o, i) => `<option ${i === v ? "selected" : ""}>${o}</option>`).join("")}</select>`;
const sw = (label, on) => `<input class="sw" type="checkbox" role="switch" aria-label="${label}" ${on ? "checked" : ""}>`;
const key = (label, k) => `<button class="keybtn" data-key aria-label="${label}: ${k ?? "not set"}. Press to change">${k ? k.split("+").map((x) => `<kbd>${x}</kbd>`).join(" ") : ""}<span class="act">${k ? "Change" : "Set a key"}</span></button>`;
const opt = (label, help, ctl, words = "", extra = "") => `<div class="opt ${help ? "" : "one"}" data-w="${(label + " " + help + " " + words).toLowerCase().replace(/"/g, "")}"><span class="lab">${label}</span>${help ? `<span class="help">${help}</span>` : ""}<span class="ctl">${ctl}</span>${extra}</div>`;
function settings() {
  const ai = S === "ai";
  shell("settings", `<div class="set"><h1 class="sr">Settings</h1><input class="in" type="search" aria-label="Find a setting" placeholder="Find a setting" value="${S === "search" ? "clip" : ""}"><p id="none" class="soft" hidden></p>
  <section><h2>Keys</h2>
   ${opt("Talk", "Hold it and talk, or tap it once to start and again to finish.", key("Talk", "F9"), "hotkey shortcut push hold toggle hands-free")}
   ${opt("Fix the last one", "Opens your latest dictation, ready to correct or try again.", key("Fix the last one", "Ctrl+Alt+F"), "hotkey correct retry")}</section>
  <section><h2>Listening</h2>
   ${opt("Microphone", "", sel("Microphone", ["Same as the system (Blue Yeti)", "Blue Yeti", "Built-in microphone"]), "input device audio", `<div class="wide" id="mic"><canvas></canvas></div>`)}
   ${opt("Languages you speak", "It works out which one you're using.", `<span>English, German</span><button class="btn" data-t="Language list opens here">Change</button>`, "second language")}
   ${opt("Speech model", "Cohere Transcribe 2 Nano, 528 MB, on your graphics card.", `<a class="btn abtn" href="${link("model")}">Change</a>`, "gpu cpu whisper parakeet download")}</section>
  <section><h2>Writing</h2>
   ${opt("Leave out “um” and “uh”", "", sw("Leave out um and uh", true), "filler words")}
   ${opt("Spoken commands", "Say “new paragraph” or “scratch that”.", sw("Spoken commands", true), "punctuation")}
   ${opt("Rewrite with AI", ai ? "Your text, not your voice, is sent to the service you pick." : "Off. Text stays exactly as you said it, and stays here.", sw("Rewrite with AI", ai), "cleanup llm provider openai anthropic ollama key style", ai ? `<div class="wide two"><div><label class="small" for="svc">Service</label><br><select id="svc" class="in" style="width:100%"><option>Ollama, on this computer</option><option>Anthropic</option><option>OpenAI</option><option>Another address…</option></select></div><div><label class="small" for="how">How it should read</label><br><select id="how" class="in" style="width:100%"><option>Tidy: fix grammar, keep my words</option><option>Formal</option><option>Casual</option></select></div></div><p class="wide small soft" role="status">Ollama answered. Rewriting adds a short wait to each dictation.</p>` : "")}</section>
  <section><h2>VoiceFlow</h2>
   ${opt("Sounds", "One when it starts, a different one when it stops.", sw("Sounds", true), "cues audio")}
   ${opt("Start when I log in", "", sw("Start when I log in", true), "launch autostart")}
   ${opt("Look", "", sel("Look", ["Same as the system", "Light", "Dark"]), "theme dark light")}
   ${opt("Keep dictations for", "", sel("Keep dictations for", ["7 days", "30 days", "90 days", "Always"], 2), "history retention delete privacy")}
   ${opt("Keep recordings for a day", "So you can play one back, or try again if no text came out. They stay on this computer.", sw("Keep recordings for a day", true), "audio history retry privacy")}</section>
  <details class="more" ${S === "more" ? "open" : ""}><summary>Rarely needed</summary>
   ${opt("Paste the last one again", "", key("Paste the last one again"), "hotkey")}
   ${opt("Show the pill", "", sel("Show the pill", ["Bottom of the screen", "Top of the screen", "Never"]), "overlay position")}
   ${opt("Add a space after each dictation", "", sw("Add a space after each dictation", false), "trailing")}
   ${opt("Apps that need something different", "Terminals and remote desktops are already handled.", `<button class="btn" data-t="App picker opens here">Add an app</button>`, "per-app paste shortcut clipboard only")}
   ${opt("This computer", "What works here, and how to fix what doesn't.", `<a class="btn abtn" href="${link("computer")}">Open</a>`, "system check wayland paths folder diagnostics")}
   ${opt("Set up again", "", `<a class="btn abtn" href="${link("onboarding")}">Start</a>`, "onboarding")}
   ${opt("Erase everything", "Dictations, words, meetings and settings. Speech models stay.", `<button class="btn danger" data-t="Asks you to type ERASE first">Erase…</button>`, "reset delete")}
  </details></div>`);
  const mic = $("#mic canvas");
  const a = VFAurora.create(mic, { w: $("#mic").clientWidth, h: 56, slope: 0.02, thin: 0.16, wide: 0.5, bend: 0.45, speed: 60, still: calm, palette: dark() ? "night" : "print" });
  let i = 60; for (let k = 0; k < 330; k++) { a.push(L[i++ % L.length]); a.step(1 / 30); }
  if (!calm && Q.get("live")) VFAurora.run(a, () => a.push(L[i++ % L.length])).start();
  const find = $("[type=search]"), more = $("details");
  const filter = () => {
    const q = find.value.trim().toLowerCase(); let n = 0;
    $$(".opt").forEach((o) => { const ok = !q || o.dataset.w.includes(q); o.hidden = !ok; o.style.display = ok ? "" : "none"; n += ok; });
    $$("section").forEach((s) => (s.style.display = $$(".opt", s).some((o) => !o.hidden) ? "" : "none"));
    more.style.display = $$(".opt", more).some((o) => !o.hidden) ? "" : "none"; if (q) more.open = true;
    $("#none").hidden = n > 0; $("#none").textContent = `No setting matches “${find.value}”.`;
  };
  find.oninput = filter; if (S === "search") filter();
  app.onclick = (e) => {
    const k = e.target.closest("[data-key]"), t = e.target.closest("[data-t]");
    if (t) toast(t.dataset.t);
    if (k) { const old = k.innerHTML; k.textContent = "Press the keys…"; k.onkeydown = (ev) => { ev.preventDefault(); if (["Control", "Alt", "Shift", "Meta"].includes(ev.key)) return; k.onkeydown = null; k.innerHTML = ev.key === "Escape" ? old : [ev.ctrlKey && "Ctrl", ev.altKey && "Alt", ev.shiftKey && "Shift", ev.key.length === 1 ? ev.key.toUpperCase() : ev.key].filter(Boolean).map((x) => `<kbd>${x}</kbd>`).join(" ") + ` <span class="act">Change</span>`; }; }
  };
}
function model() {
  const dl = S === "downloading";
  shell("settings", `<p class="small"><a href="${link("settings")}">Settings</a></p><h1 style="margin:8px 0">Speech model</h1><p class="soft" style="margin-bottom:24px">Models run on this computer. Your voice is never uploaded.</p>
  <ul class="rows" role="radiogroup" aria-label="Speech model">
   ${[["Recommended", "Cohere Transcribe 2 Nano. 14 languages. 528 MB.", "on"], ["Smaller", "Same model, squeezed. For computers with little memory. 335 MB.", ""], ["Most accurate", "Cohere Transcribe 2. Slower without a graphics card. 1.4 GB.", dl ? "dl" : ""], ["Most languages", "Whisper large v3 turbo. 100 languages. 536 MB.", ""]].map(([n, d, st]) => `<li><div><p class="t">${n}</p><p class="small soft">${d}</p>${st === "dl" ? `<div class="bar" role="progressbar" aria-label="Download" aria-valuenow="43" style="margin-top:10px"><i style="width:43%"></i></div>` : ""}</div>${st === "on" ? `<span><span aria-hidden="true">✓</span> In use</span>` : st === "dl" ? `<span class="acts"><span class="small num">0.6 of 1.4 GB</span><button class="btn">Stop</button></span>` : `<button class="btn">Download</button>`}</li>`).join("")}</ul>
  <details class="more"><summary>Every model</summary><p class="small soft" style="padding-bottom:16px">Parakeet, Qwen3-ASR, GigaAM and files you already have.</p><button class="btn">Use a model file…</button></details>`);
  app.onclick = (e) => { const b = e.target.closest("button"); if (b) toast(b.textContent === "Stop" ? "Download stopped" : b.textContent === "Download" ? "Downloading. You can keep dictating." : "File picker opens here"); };
}
function computer() {
  const rows = [["Shortcut", "Works. GNOME passes F9 to VoiceFlow.", 1], ["Pasting", "Works in every app you've used.", 1], ["Microphone", "Blue Yeti, sounds fine.", 1], ["Graphics card", "RTX 3060. Speech runs on it.", 1], ["Recording the other side of a call", "Not available. Meetings will only have your microphone.", 0, "PipeWire isn't running. Install it, then log in again."]];
  shell("settings", `<p class="small"><a href="${link("settings")}">Settings</a></p><h1 style="margin:8px 0 24px">This computer</h1><ul class="rows">${rows.map(([n, d, ok, fix]) => `<li><div><p class="t">${n}</p><p class="small ${ok ? "soft" : "alert"}">${d}</p>${fix ? `<p class="small">${fix}</p>` : ""}</div>${ok ? "" : `<button class="btn" data-t="Copied: sudo pacman -S pipewire">Copy the command</button>`}</li>`).join("")}</ul>
  <div class="acts" style="margin-top:24px"><button class="btn" data-t="Copied. It has no dictated text in it.">Copy details for a bug report</button><button class="btn" data-t="Opens the folder">Open the data folder</button></div>`);
  app.onclick = (e) => { const t = e.target.closest("[data-t]"); if (t) toast(t.dataset.t); };
}

/* ---------- Meetings ---------- */
const MEET = [["Export planning", "Today, 10:30", "42 min"], ["Interview with a night-shift nurse", "Yesterday, 15:00", "1 h 08 min"], ["Quarterly numbers", "Monday, 09:00", "31 min"]];
function meetings() {
  const head = `<h1 class="sr">Meetings</h1><div class="acts" style="margin-bottom:24px"><a class="btn main abtn" href="${link("recording")}">Record a meeting</a><button class="btn" data-t="File picker opens here">Open an audio file</button></div>`;
  shell("meetings", S === "empty" ? `${head}<div class="empty"><p class="big">No meetings yet.</p><p>Record a call and VoiceFlow writes down both sides: your microphone and whatever the computer plays. Nothing joins the call, so tell people you're recording.</p></div>`
    : `${head}<ul class="rows">${S === "job" ? `<li><div><p class="t">Budget call</p><p class="small soft" role="status">Writing it down, about 2 minutes left</p><div class="bar" role="progressbar" aria-label="Transcribing" aria-valuenow="64" style="margin-top:10px"><i style="width:64%"></i></div></div><button class="btn" data-t="Stopped. The recording is kept.">Stop</button></li><li><div><p class="t">Supplier call</p><p class="small alert">The transcript failed: not enough memory. The recording is safe.</p></div><button class="btn" data-t="Trying again">Try again</button></li>` : ""}${MEET.map(([t, d, l]) => `<li><div><a class="t" href="${link("meeting")}">${t}</a><p class="small soft">${d}</p></div><span class="small soft num">${l}</span></li>`).join("")}</ul>`);
  app.onclick = (e) => { const t = e.target.closest("[data-t]"); if (t) toast(t.dataset.t); };
}
const other = L.map((_, i) => L[(i + 175) % L.length]);
const gate = (lv, on) => lv.map((v, i) => (on(i / lv.length) ? v : 0));
function flip(c) { c.style.transform = "scaleY(-1)"; }
function recording() {
  shell("meetings", `<div class="head"><input class="in" style="max-width:420px;font:var(--t-head)" aria-label="Meeting name" value="Thursday 24 December, 10:30"><p class="small soft" role="status">${S === "paused" ? "Paused" : "Recording"}</p></div>
  <p class="clock" role="timer" aria-label="Recorded time">12:47</p>
  <div class="live"><p class="who"><span>You, Blue Yeti</span></p><canvas id="me"></canvas><div class="mid"></div><canvas id="them"></canvas><p class="who"><span class="${S === "deaf" ? "alert" : ""}">${S === "deaf" ? "No sound from the call for a minute. Is it playing through these speakers?" : "Everyone else, from the computer"}</span></p></div>
  <div class="acts"><button class="btn main big" id="stop">Stop and write it down</button><button class="btn big" id="pause">${S === "paused" ? "Carry on" : "Pause"}</button></div>
  <label for="notes" style="display:block;margin:40px 0 8px;font-weight:600">Notes</label><textarea id="notes" class="in" rows="4" placeholder="Anything you type here is kept with the transcript."></textarea>`);
  const w = $(".live").clientWidth, pal = dark() ? "night" : "print";
  const me = VFAurora.create($("#me"), { w, h: 96, slope: 0.02, thin: 0.12, wide: 0.6, bend: 0.5, wave: 0.07, palette: pal }), them = VFAurora.create($("#them"), { w, h: 96, slope: 0.02, thin: 0.12, wide: 0.6, bend: 0.5, wave: 0.07, seed: 3, palette: pal });
  flip($("#them"));
  me.print(gate(L, (x) => x < 0.3 || (x > 0.62 && x < 0.86)), { fold: 0 });
  them.print(S === "deaf" ? L.map(() => 0) : gate(other, (x) => (x > 0.3 && x < 0.6) || x > 0.85), { fold: 0, seed: 300 });
  $("#pause").onclick = (e) => { const p = e.target.textContent === "Pause"; e.target.textContent = p ? "Carry on" : "Pause"; $("[role=status]").textContent = p ? "Paused" : "Recording"; };
  $("#stop").onclick = () => (location.href = link("meetings", "job"));
}
const TALK = [["You", "0:04", "Morning. Two things today: the export, and when we tell customers."], ["Them", "0:11", "Export first. The file is right, but it takes forty seconds on the old laptops, and people think it hung."], ["You", "0:26", "Can we show the first page straight away and keep writing in the background?"], ["Them", "0:33", "Yes. That's a day of work, maybe two. I'd rather do that than a progress bar."], ["Them", "0:41", "Then I'll hold the announcement until Wednesday, so we don't promise something people can't see yet."], ["You", "0:52", "Good. Wednesday it is."]];
function meeting() {
  shell("meetings", `<p class="small"><a href="${link("meetings")}">Meetings</a></p><div class="head" style="margin:8px 0 4px"><h1>Export planning</h1><div class="acts"><button class="btn" data-t="Copied the transcript">Copy</button>${sel("Save as", ["Save as…", "Text", "Markdown", "Subtitles (SRT)", "JSON"])}</div></div><p class="small soft">Today, 10:30. 42 minutes.</p>
  <div class="scrub"><div class="live" style="margin:8px 0 4px;position:relative" id="bar"><canvas id="me"></canvas><div class="mid"></div><canvas id="them"></canvas><span class="head-line" style="left:14%"></span></div><div class="acts" style="justify-content:space-between"><button class="btn" id="pl">Play</button><input type="range" class="sr" aria-label="Position in the recording" min="0" max="100" value="14"><span class="small soft num">5:53 of 42:10</span></div></div>
  ${S === "nosummary" ? "" : `<section style="margin-bottom:32px"><h2 style="margin-bottom:6px">In short</h2><p>The export will show its first page at once and finish in the background. The announcement moves to Wednesday.</p></section>`}
  <h2>What was said</h2><ol>${TALK.map(([w, t, x]) => `<li class="turn"><div><p class="who">${w}</p><button class="act num" data-seek aria-label="Play from ${t}">${t}</button></div><p>${x}</p></li>`).join("")}</ol>`);
  const w = $("#bar").clientWidth, pal = dark() ? "night" : "print";
  const me = VFAurora.create($("#me"), { w, h: 48, slope: 0.01, thin: 0.14, wide: 0.6, bend: 0.4, wave: 0.06, palette: pal, smooth: 0.02 }), them = VFAurora.create($("#them"), { w, h: 48, slope: 0.01, thin: 0.14, wide: 0.6, bend: 0.4, wave: 0.06, palette: pal, smooth: 0.02 });
  flip($("#them"));
  const long = Array.from({ length: 300 }, (_, i) => L[(i * 7) % L.length] * (0.6 + 0.4 * Math.sin(i * 0.31)));
  const talk = (x) => Math.sin(x * 23) + Math.sin(x * 57) * 0.6 > 0.15;
  me.print(gate(long, talk), { fold: 0 }); them.print(gate([...long].reverse(), (x) => !talk(x)), { fold: 0, seed: 90 });
  const line = $(".head-line"), r = $("[type=range]"), go = (k) => { line.style.left = `${k * 100}%`; r.value = k * 100; const s = Math.round(k * 2530); $(".scrub .num").textContent = `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")} of 42:10`; };
  $("#bar").onclick = (e) => go((e.clientX - $("#bar").getBoundingClientRect().left) / w);
  r.oninput = () => go(r.value / 100);
  $("#pl").onclick = (e) => (e.target.textContent = e.target.textContent === "Play" ? "Pause" : "Play");
  app.onclick = (e) => { const t = e.target.closest("[data-t]"), s = e.target.closest("[data-seek]"); if (t) toast(t.dataset.t); if (s) { const [m, x] = s.textContent.split(":"); go((+m * 60 + +x) / 2530); $("#pl").textContent = "Pause"; } };
}

/* ---------- Onboarding ---------- */
function onboarding() {
  const step = S || "start";
  const model = { start: null, mic: 148, silent: 148, key: 391, nokey: 391, wait: 480, done: 528, dlfail: 212 }[step];
  const foot = model == null ? "" : step === "dlfail" ? `<p class="small alert" role="alert">The download stopped at 212 of 528 MB. Check your connection.</p><button class="btn" data-t="Carrying on from 212 MB">Try again</button>` : model === 528 ? "" : `<p class="small soft num" role="status">Getting the speech model, ${model} of 528 MB. Carry on meanwhile.</p><div class="bar" role="progressbar" aria-label="Speech model download" aria-valuenow="${Math.round(model / 5.28)}"><i style="width:${model / 5.28}%"></i></div>`;
  const body = {
    start: `<h1 class="hero">Hold a key. Talk.<br>Let go, and it's written.</h1><p class="lead">In your terminal, your editor, any app. Your voice is turned into text on this computer and never leaves it.</p><div class="acts"><a class="btn main big abtn" href="${link("onboarding", "mic")}">Set it up</a><span class="small soft">Downloads 528 MB once. After that it works offline.</span></div>`,
    mic: `<h1 class="hero">Say something.</h1><p class="lead">What you see below is your voice. Louder is wider.</p><div class="acts"><a class="btn main big abtn" href="${link("onboarding", "key")}">That's me</a>${sel("Microphone", ["Blue Yeti", "Built-in microphone"])}</div>`,
    silent: `<h1 class="hero">Say something.</h1><p class="lead">Nothing yet from the built-in microphone. Try another one, or check that it isn't muted.</p><div class="acts">${sel("Microphone", ["Built-in microphone", "Blue Yeti"])}<a class="act" href="${link("onboarding", "key")}">Skip for now</a></div>`,
    key: `<h1 class="hero">Hold <kbd class="big" style="vertical-align:6px">F9</kbd> and say a sentence.</h1><div><label class="sr" for="try">Your words appear here</label><textarea id="try" class="in try" placeholder="Your words appear here."></textarea></div><div class="acts"><button class="btn" data-t="Press the key you'd rather hold">Use another key</button><a class="act" href="${link("onboarding", "done")}">Skip</a></div>`,
    nokey: `<h1 class="hero">Hold <kbd class="big" style="vertical-align:6px">F9</kbd> and say a sentence.</h1><div class="note bad" role="alert" style="margin:0;max-width:620px"><h2>Hyprland needs one line first</h2><p>It doesn't let apps claim a key by themselves. Add this to <span class="code">hyprland.conf</span>. This page moves on when it works.</p><p class="code" style="font-size:13px;overflow-wrap:anywhere">bind = , F9, global, io.github.infiniv.VoiceFlow:hold</p><div class="acts"><button class="btn main" data-t="Copied">Copy the line</button><button class="btn" data-t="Adds the line, and says so in the file">Add it for me</button></div></div>`,
    done: `<h1 class="hero">That's all there is to it.</h1><div><label class="sr" for="try">Your words</label><textarea id="try" class="in try">Look at the failing test, tell me why it fails, and don't change anything yet.</textarea></div><p class="lead">It works the same in every app, and in your agent's prompt. For a long one, tap <kbd>F9</kbd> to start and tap it again to finish.</p><div class="acts"><a class="btn main big abtn" href="${link("dictation", "empty")}">Done</a><label style="display:inline-flex;gap:10px;align-items:center"><input class="sw" type="checkbox" role="switch" checked> Start when I log in</label></div>`,
  };
  body.wait = body.key; body.dlfail = body.mic;
  app.style.height = "100%";
  app.innerHTML = `<div class="ob"><header><img class="logo-l" src="light-logo.png" alt="VoiceFlow"><img class="logo-d" src="dark-logo.png" alt="VoiceFlow">${step === "done" ? "" : `<span class="small soft">${{ start: 1, mic: 2, silent: 2, dlfail: 2, key: 3, wait: 3, nokey: 3 }[step]} of 3</span>`}</header><main class="body">${body[step]}</main>${step === "nokey" ? "<span></span>" : "<canvas class='sky' aria-hidden='true'></canvas>"}<footer ${foot ? "" : "hidden"}>${foot}</footer></div>`;
  if (step !== "nokey") {
    // One scene, the logo at full size, and each step shows a different moment of it: speaking, listening, waiting, written.
    const small = innerWidth < 760;
    const a = VFAurora.create($(".sky"), { w: innerWidth, h: small ? 300 : 460, slope: 0.17, cy: 0.42, thin: 0.27, wide: 0.24, wave: 0.12, bend: 1.05, seed: 0.9, speed: 90, ends: false, still: calm, palette: dark() ? "night" : "print" });
    let i = 40, clock = 0; const quiet = step === "silent" || step === "key" || step === "wait";
    const feed = () => a.push(quiet ? 0 : L[(i += 1) % L.length]);
    for (let k = 0; k < 400; k++) { feed(); a.step(1 / 30); }
    if (step === "done") { a.set("transcribing"); a.setStill(true); }
    if (step === "start") { a.set("transcribing"); if (calm) a.setStill(true); else { for (let k = 0; k < 9; k++) a.step(1 / 30); if (Q.get("live") !== "0") { a.set("recording"); let shows = 0; const r = VFAurora.run(a, (dt) => { feed(); clock += dt; if (a.state === "recording" && clock > 5) { a.set("transcribing"); clock = 0; } else if (a.state === "transcribing" && clock > 4 && ++shows < 3) { a.set("recording"); clock = 0; } else if (shows >= 3) a.setStill(true), r.stop(); }); r.start(); } } }
    if (!calm && Q.get("live") !== "0" && ["mic", "dlfail", "silent"].includes(step)) VFAurora.run(a, feed).start();
  }
  app.onclick = (e) => { const t = e.target.closest("[data-t]"); if (t) toast(t.dataset.t); };
}

const REST = {
  meetings: { h: 460, slope: 0.3, cy: 0.5, thin: 0.3, wide: 0.2, seed: 2.2, at: "bottom", lit: 0.8 },
  words: { h: 420, slope: -0.26, cy: 0.5, thin: 0.3, wide: 0.2, seed: 5.1, at: "bottom", lit: 0.42 },
  settings: { h: 380, slope: 0.3, cy: 0.62, thin: 0.3, wide: 0.2, seed: 8, at: "bottom", lit: 0.24 },
}[document.body.dataset.sky];
if (REST && document.body.dataset.screen !== "meeting") {
  const c = document.createElement("canvas"); c.className = REST.at; $("#air").append(c);
  VFAurora.create(c, { w: innerWidth, palette: dark() ? "night" : "print", ends: false, ...REST }).rest(0.6);
}

({ dictation, words, settings, model, computer, meetings, recording, meeting, onboarding })[document.body.dataset.screen]();
