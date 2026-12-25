// Renders the aurora states without a browser: the drawing is plain arithmetic, so node can run it. usage: node sheet.mjs out.ppm-prefix
import fs from "node:fs"; import vm from "node:vm"; import path from "node:path"; import { execFileSync } from "node:child_process";
const dir = path.resolve(import.meta.dirname, ".."), out = process.argv[2];
globalThis.window = globalThis;
for (const f of ["levels/jfk.js", "aurora.js"]) vm.runInThisContext(fs.readFileSync(path.join(dir, f), "utf8"));
const L = VFAurora.levelsOf(VF_LEVELS);
const canvas = () => { const c = { style: {}, getContext: () => ({ createImageData: (w, h) => ({ width: w, height: h, data: new Uint8ClampedArray(w * h * 4) }), putImageData: (i) => (c.img = i) }) }; return c; };
const save = (c, name, bg) => { const { width: w, height: h, data: d } = c.img, b = Buffer.alloc(w * h * 3); for (let i = 0; i < w * h; i++) for (let k = 0; k < 3; k++) b[i * 3 + k] = (d[i * 4 + k] * d[i * 4 + 3] + bg[k] * (255 - d[i * 4 + 3])) / 255; fs.writeFileSync(name + ".ppm", Buffer.concat([Buffer.from(`P6 ${w} ${h} 255\n`), b])); };
const shots = [["recording", 40], ["recording", 85], ["recording", 250], ["transcribing", 0.12], ["transcribing", 0.8], ["sent", 0.3], ["unheard", 0], ["blocked", 0], ["failed", 0], ["recording", 85, true], ["transcribing", 1, true]];
const files = [];
shots.forEach(([s, at, still], n) => { const c = canvas(), a = VFAurora.create(c, { w: 132, h: 26, dpr: 2, dotR: 6.5, still }); for (let i = 0; i < (s === "recording" ? at : 160); i++) { a.push(L[i]); a.step(1 / 30); } if (s !== "recording") { a.set(s); for (let q = 0; q < at; q += 1 / 30) a.step(1 / 30); } save(c, `${out}-${n}`, [11, 18, 19]); files.push(`${out}-${n}.ppm`); });
[["print", [245, 247, 245]], ["night", [12, 19, 20]]].forEach(([p, bg]) => { const c = canvas(), a = VFAurora.create(c, { w: 720, h: 58, dpr: 2, dot: false, hemPad: 3, palette: p }); a.print(L, {}); save(c, `${out}-${p}`, bg); });
execFileSync("magick", ["montage", ...files, "-tile", "3x", "-geometry", "+16+16", "-background", "#0b1213", `${out}-states.png`]);
execFileSync("magick", [`${out}-states.png`, "-scale", "160%", `${out}-states.png`]);
execFileSync("magick", [`${out}-print.ppm`, `${out}-night.ppm`, "-append", `${out}-print.png`]);
