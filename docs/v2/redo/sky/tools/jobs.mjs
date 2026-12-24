// Prints the screenshot list: every screen and state, light and dark, at the real window size (1120x760 at 115% zoom).
const S = { onboarding: ["start", "mic", "silent", "dlfail", "key", "nokey", "done"], dictation: ["", "empty", "loading", "error", "setup", "blocked", "failed", "retried", "unheard", "fix", "learned", "search", "nomatch"], words: ["", "empty"], meetings: ["", "empty", "job"], recording: ["", "deaf"], meeting: [""], settings: ["", "ai", "more", "search"], model: ["", "downloading"], computer: [""] };
const full = new Set(["dictation", "dictation-failed", "dictation-retried", "dictation-unheard", "settings", "settings-ai", "settings-more", "words", "meeting"]);
const only = process.argv[2]?.split(",");
const j = [];
for (const d of [false, true]) {
  const t = d ? "dark" : "light";
  for (const [f, states] of Object.entries(S)) for (const s of states) { const n = f + (s ? "-" + s : ""); j.push({ name: `${n}-${t}`, path: `${f}.html?live=0${s ? "&state=" + s : ""}`, w: 974, h: 661, dpr: 1.5, dark: d, full: full.has(n) }); }
  j.push({ name: `pill-${t}`, path: "pill.html", w: 1010, h: 330, dpr: 2, dark: d, full: true });
  j.push({ name: `pill-still-${t}`, path: "pill.html?still", w: 1010, h: 330, dpr: 2, dark: d, full: true });
  for (const f of ["dictation", "settings", "meeting", "onboarding"]) j.push({ name: `narrow-${f}-${t}`, path: `${f}.html?live=0${f === "onboarding" ? "&state=mic" : ""}`, w: 487, h: 661, dark: d, js: "(()=>{const o=document.documentElement.scrollWidth-innerWidth;if(o>0)return 'overflow '+o})()" });
}
j.push({ name: "pill-photo", path: "pill.html?bg=pic&theme=dark", w: 1010, h: 330, dpr: 2, full: true });
for (const f of ["curtain", "sky", "mark"]) j.push({ name: `direction-${f}`, path: `directions/${f}.html`, w: 974, h: 661, full: true, wait: 1200 });
console.log(JSON.stringify(only ? j.filter((x) => only.some((o) => x.name.startsWith(o))) : j));
