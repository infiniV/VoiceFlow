/* VoiceFlow aurora: one wide, folded ribbon of light. Small framebuffer, no library, no GPU, no filters.
 * Four folds, green, teal, blue and violet, share one slow S-bend, but each also drifts on its own curve, so they part,
 * meet and cross like cloth. Each fold is a bright soft crest with a long glow above it. The voice makes the sheet wider and brighter; the loudness is smoothed over a
 * long stretch, so it swells and never spikes. */
(() => {
  const clamp = (v, a = 0, b = 1) => (v < a ? a : v > b ? b : v), mix = (a, b, k) => a + (b - a) * k;
  const PALETTES = {
    night: { gain: 1, white: 1, body: [[38, 236, 128], [18, 214, 206], [40, 72, 250], [138, 58, 244]], crest: [[168, 255, 196], [178, 255, 248], [128, 170, 255], [242, 190, 255]] },
    print: { gain: 0.78, white: 1, body: [[52, 214, 132], [32, 204, 206], [78, 116, 250], [158, 96, 246]], crest: [[214, 255, 228], [220, 255, 252], [206, 222, 255], [250, 224, 255]] },
  };
  //            place  drift  bend  speed phase  glow  light: how strong, and how it comes and goes along the fold
  const FOLDS = [[-0.4, 0.17, 1.05, 0.3, 0.2, 0.62, 0.95, 0.8, 0.0], [-0.08, 0.24, 1.45, -0.24, 1.9, 0.44, 1.0, 1.15, 1.6], [0.2, 0.22, 0.85, 0.18, 3.4, 0.52, 0.95, 0.7, 3.4], [0.46, 0.2, 1.25, -0.2, 4.9, 0.36, 1.0, 0.95, 5.2]];
  // exp() is most of the cost, so its three shapes come from tables: the glow above a fold, the soft edge under it, the crest.
  const TN = 2048, GLOW = new Float32Array(TN + 1), EDGE = new Float32Array(TN + 1), CREST = new Float32Array(TN + 1), ALPHA = new Uint8Array(TN + 1);
  for (let i = 0; i <= TN; i++) { const x = (i / TN) * 4; GLOW[i] = Math.exp(-x * 1.7); EDGE[i] = Math.exp(-x * x * 1.1); CREST[i] = Math.exp(-x * x * 0.8) * 0.75; ALPHA[i] = 255 * (1 - Math.exp(-1.25 * x)); }
  const hash = (n) => { const x = Math.sin(n * 127.1) * 43758.5453; return x - Math.floor(x); };
  const noise = (x) => { const i = Math.floor(x), f = x - i; return mix(hash(i), hash(i + 1), f * f * (3 - 2 * f)); };

  function meter() {
    let peak = -30, out = 0;
    return (rms) => {
      const db = 20 * Math.log10(Math.max(rms, 1e-5));
      peak = Math.max(peak - 0.05, db, -42);
      const v = clamp((db - (peak - 26)) / 26);
      return (out += (v - out) * (v > out ? 0.3 : 0.09));
    };
  }

  function create(canvas, o = {}) {
    const w = o.w ?? canvas.clientWidth, h = o.h ?? canvas.clientHeight;
    const res = o.res ?? (w * h > 50000 ? 0.4 : 1.25), W = Math.max(2, Math.round(w * res)), H = Math.max(2, Math.round(h * res));
    canvas.width = W; canvas.height = H; canvas.style.width = w + "px"; canvas.style.height = h + "px";
    const ctx = canvas.getContext("2d"), img = ctx.createImageData(W, H), px = img.data;
    const seed = o.seed ?? 0, cy = o.cy ?? 0.56, slope = o.slope ?? 0.16, thin = o.thin ?? 0.2, wide = o.wide ?? 0.5, wave = o.wave ?? 0.1, bend = o.bend ?? 1;
    const hist = new Float32Array(W), E = new Float32Array(W), tmp = new Float32Array(W);
    let pal, level = 0, soft = 0, t = o.t ?? 0, carry = 0, state = "recording", still = !!o.still;
    const setPalette = (n) => { pal = PALETTES[n]; };
    setPalette(o.palette ?? "night");
    const blur = (src) => {
      const r = Math.max(2, Math.round(W * (o.smooth ?? 0.075)));
      E.set(src);
      for (let pass = 0; pass < 3; pass++) {
        let s = 0; for (let i = -r; i <= r; i++) s += E[clamp(i, 0, W - 1)];
        for (let i = 0; i < W; i++) { tmp[i] = s / (2 * r + 1); s += E[Math.min(W - 1, i + r + 1)] - E[Math.max(0, i - r)]; }
        E.set(tmp);
      }
    };
    const R = new Float32Array(H), G = new Float32Array(H), B = new Float32Array(H), FADE = new Float32Array(H);
    for (let Y = 0; Y < H; Y++) FADE[Y] = clamp(Y / (H * 0.14)) * clamp((H - 1 - Y) / (H * 0.14));
    const K = FOLDS.length, yk = new Float32Array(K), gk = new Float32Array(K), uk = new Float32Array(K);
    function paint() {
      px.fill(0);
      for (let X = 0; X < W; X++) {
        const u = X / W, q = (X / res / h) * bend + seed, e = E[X];
        const mid = h * (cy - slope * (u - 0.5) * 2 + wave * (0.66 * Math.sin(q * 1.15 + t * 0.4) + 0.34 * Math.sin(q * 2.3 - t * 0.27 + 2)));
        const th = h * (thin + wide * e), lit = (0.62 + 0.55 * e) * (o.lit ?? 1) * pal.gain, ends = o.ends === false ? 1 : clamp(u / 0.08) * clamp((1 - u) / 0.08);
        for (let j = 0; j < K; j++) {
          const f = FOLDS[j];
          yk[j] = mid + th * (f[0] + f[1] * Math.sin(q * f[2] * 1.3 + f[4] + t * f[3]));
          gk[j] = lit * ends * f[6] * (0.6 + 0.4 * Math.sin(q * f[7] * 1.4 + f[8] + t * 0.22));
          uk[j] = th * f[5] * (0.72 + 0.56 * noise(q * (j ? 2.2 : 4.4) + j * 11 + t * 0.15));   // the glow breathes, softly
        }
        const line = Math.max(1.1, th * 0.045), under = Math.max(1.6, th * 0.075), iu = TN / 4 / under, il = TN / 4 / line;
        R.fill(0); G.fill(0); B.fill(0);
        for (let j = 0; j < K; j++) {
          // each fold only touches the rows it lights
          const y0 = yk[j], ig = TN / 4 / uk[j], g = gk[j], b0 = pal.body[j], c0 = pal.crest[j], b1 = b0[0] * g, b2 = b0[1] * g, b3 = b0[2] * g, c1 = c0[0] * g, c2 = c0[1] * g, c3 = c0[2] * g;
          const from = Math.max(0, Math.ceil((y0 - uk[j] * 3) * res)), to = Math.min(H - 1, Math.floor((y0 + under * 3) * res));
          for (let Y = from; Y <= to; Y++) {
            const d = Y / res - y0, m = d < 0 ? -d : d, a = d < 0 ? GLOW[(m * ig) | 0] : EDGE[(m * iu) | 0], k = m * il < TN ? CREST[(m * il) | 0] : 0;
            R[Y] += b1 * a + c1 * k; G[Y] += b2 * a + c2 * k; B[Y] += b3 * a + c3 * k;
          }
        }
        for (let Y = 0, i = X * 4; Y < H; Y++, i += W * 4) {
          const r = R[Y], g = G[Y], b = B[Y], m = r > g ? (r > b ? r : b) : g > b ? g : b; if (m < 1.2) continue;
          const n = 255 / m; px[i] = r * n; px[i + 1] = g * n; px[i + 2] = b * n;
          px[i + 3] = ALPHA[Math.min(TN, (m * (TN / 4 / 255)) | 0)] * FADE[Y];
        }
      }
      ctx.putImageData(img, 0, 0);
    }
    const render = () => { blur(hist); paint(); };
    return {
      canvas, render, setPalette, get state() { return state; },
      set(s) { state = s; render(); }, setStill(v) { still = v; render(); }, push(v) { level = v; },
      step(dt) {
        soft += (level - soft) * Math.min(1, dt * 7);
        if (still) hist.fill(soft); else { t += dt * (0.55 + 0.9 * soft); carry += dt * (o.speed ?? 44) * res; while (carry >= 1) { hist.copyWithin(1, 0, W - 1); hist[0] = soft; carry--; } }
        render(); return state === "recording";
      },
      /** A finished recording: the same ribbon, wide where the voice was loud. */
      print(levels, p = {}) { const m = levels.length; for (let X = 0; X < W; X++) hist[X] = levels[Math.min(m - 1, (X / W) * m | 0)] * (p.scale ?? 1); render(); },
      /** A sky with no recording behind it. */
      rest(v = 0.6) { hist.fill(v); render(); },
    };
  }
  function run(a, onFrame) {
    let last = 0, raf = 0;
    const tick = (now) => { raf = 0; if (now - last >= 28) { const dt = last ? Math.min(0.1, (now - last) / 1000) : 1 / 30; last = now; onFrame?.(dt); if (!a.step(dt)) { last = 0; return; } } raf = requestAnimationFrame(tick); };
    return { start() { if (!raf && document.visibilityState !== "hidden") raf = requestAnimationFrame(tick); }, stop() { cancelAnimationFrame(raf); raf = 0; last = 0; } };
  }
  const levelsOf = (rms) => { const m = meter(); return rms.map(m); };
  window.VFAurora = { create, run, meter, levelsOf, PALETTES };
})();
