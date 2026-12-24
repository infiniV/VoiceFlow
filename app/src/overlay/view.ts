import type { DeliveredEvent, Phase } from "@/lib/bindings";

export type OverlayState = "hidden" | "recording" | "busy" | "copied" | "pasted" | "failed";
/** Aurora colour: red while recording, blue while transcribing or polishing, green while delivering and after. */
export type Tone = "rec" | "busy" | "done";

type Rgb = [number, number, number];
/** Two hues per tone; the ribbon's strands blend between them. */
export const TONES: Record<Tone, [Rgb, Rgb]> = {
  rec: [
    [248, 113, 113],
    [251, 113, 133],
  ],
  busy: [
    [96, 165, 250],
    [129, 140, 248],
  ],
  done: [
    [74, 222, 128],
    [45, 212, 191],
  ],
};

const W = 64;
const H = 16;
const STRANDS = 3;
const FRAME_MS = 1000 / 30;
const TONE_MS = 260;

export function toneFor(p: Phase): Tone | null {
  if (p === "Idle") return null;
  if (p.Recording) return "rec";
  if (p.Delivering) return "done";
  return "busy";
}

/** Vertical offsets (px from the centre line) of one strand at `n` points; `amp` in [0, 1], `t` in seconds. */
export function strand(i: number, t: number, amp: number, n = 24): number[] {
  const a = 0.6 + amp * (H / 2 - 2.6);
  return Array.from({ length: n }, (_, k) => {
    const x = k / (n - 1);
    const taper = Math.sin(Math.PI * x);
    const wave = Math.sin(x * 5.2 + t * (1.7 + i * 0.45) + i * 2.1) * 0.7 + Math.sin(x * 9.1 - t * 1.1 + i) * 0.3;
    return wave * a * taper;
  });
}

export function mixRgb(a: Rgb, b: Rgb, k: number): Rgb {
  return [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];
}

export function modelLabel(id: string): string {
  const parts = id.toLowerCase().split(/[-_]/).filter(Boolean);
  if (parts.length < 2) return id.slice(0, 6);
  return `${parts[0].slice(0, 2)}·${parts[parts.length - 1]}`;
}

export function levelToAmp(rms: number | null): number {
  if (rms == null || !Number.isFinite(rms) || rms <= 0) return 0;
  return Math.min(1, Math.sqrt(rms) * 1.6);
}

function tail(text: string, max = 56): string {
  const t = text.trim();
  return t.length > max ? `…${t.slice(t.length - max + 1)}` : t;
}

export type Overlay = {
  phase: (p: Phase) => void;
  level: (rms: number | null) => void;
  partial: (s: number, text: string) => void;
  delivered: (d: DeliveredEvent) => void;
  /** Why a take ended with nothing pasted. */
  notice: (text: string | null) => void;
  setModel: (id: string) => void;
  setReduced: (on: boolean) => void;
  state: () => OverlayState;
  tone: () => Tone;
  /** True while an animation frame is scheduled. */
  animating: () => boolean;
  el: HTMLElement;
};

export function createOverlay(root: HTMLElement, opts: { pasteHint?: string } = {}): Overlay {
  const pill = document.createElement("div");
  pill.className = "pill";
  pill.setAttribute("role", "status");
  pill.setAttribute("aria-live", "polite");
  pill.dataset.state = "hidden";
  pill.innerHTML =
    '<span class="dot"></span><span class="label"></span><span class="divider"></span><canvas class="aurora" aria-hidden="true"></canvas><span class="text"></span><span class="hint"></span>';
  root.replaceChildren(pill);
  const label = pill.querySelector<HTMLElement>(".label")!;
  const canvas = pill.querySelector<HTMLCanvasElement>(".aurora")!;
  const text = pill.querySelector<HTMLElement>(".text")!;
  const hint = pill.querySelector<HTMLElement>(".hint")!;
  const dpr = Math.max(1, Math.round(window.devicePixelRatio || 1));
  canvas.width = W * dpr;
  canvas.height = H * dpr;
  let ctx: CanvasRenderingContext2D | null = null;
  try {
    ctx = canvas.getContext("2d");
  } catch {
    ctx = null;
  }

  let state: OverlayState = "hidden";
  let take = -1;
  let tone: Tone = "rec";
  let reduced = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
  let target = 0;
  let amp = 0;
  let colour: [Rgb, Rgb] = [[...TONES.rec[0]], [...TONES.rec[1]]];
  let lastLevelAt = 0;
  let lastFrame = 0;
  let t0 = 0;
  let raf = 0;
  let hideTimer: ReturnType<typeof setTimeout> | undefined;
  let leaveTimer: ReturnType<typeof setTimeout> | undefined;
  let partialText = "";

  const draw = (t: number) => {
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, W, H);
    ctx.globalCompositeOperation = "lighter";
    ctx.lineCap = "round";
    const strands = reduced ? 1 : STRANDS;
    for (let i = 0; i < strands; i++) {
      const ys = reduced ? strand(0, 0, 0).map(() => 0) : strand(i, t, amp);
      const [r, g, b] = mixRgb(colour[0], colour[1], strands === 1 ? 0 : i / (strands - 1));
      const alpha = reduced ? 0.6 + 0.4 * amp : 0.95 - i * 0.2;
      const grad = ctx.createLinearGradient(0, 0, W, 0);
      grad.addColorStop(0, `rgba(${r},${g},${b},0)`);
      grad.addColorStop(0.5, `rgba(${r},${g},${b},${alpha})`);
      grad.addColorStop(1, `rgba(${r},${g},${b},0)`);
      ctx.strokeStyle = grad;
      ctx.lineWidth = i === 0 ? 1.6 : 1.1;
      ctx.beginPath();
      ys.forEach((y, k) => {
        const x = 2 + (k / (ys.length - 1)) * (W - 4);
        if (k === 0) ctx!.moveTo(x, H / 2 + y);
        else ctx!.lineTo(x, H / 2 + y);
      });
      ctx.stroke();
    }
  };

  const animating = () =>
    !reduced &&
    state !== "hidden" &&
    state !== "failed" &&
    pill.dataset.leaving !== "true" &&
    document.visibilityState !== "hidden";

  const tick = (now: number) => {
    raf = 0;
    if (!animating()) return;
    if (now - lastFrame >= FRAME_MS - 1) {
      const dt = lastFrame ? now - lastFrame : FRAME_MS;
      lastFrame = now;
      if (state !== "recording" || now - lastLevelAt > 200) target *= 0.85;
      const idle = state === "recording" ? 0 : 0.22;
      amp += (Math.max(target, idle) - amp) * 0.3;
      const k = 1 - Math.exp(-dt / TONE_MS);
      colour = [mixRgb(colour[0], TONES[tone][0], k), mixRgb(colour[1], TONES[tone][1], k)];
      draw((now - t0) / 1000);
    }
    raf = requestAnimationFrame(tick);
  };

  const loop = () => {
    if (raf || !animating()) return;
    lastFrame = 0;
    if (!t0) t0 = performance.now();
    raf = requestAnimationFrame(tick);
  };

  const setTone = (next: Tone) => {
    tone = next;
    pill.dataset.tone = next;
    if (reduced) {
      colour = [[...TONES[next][0]], [...TONES[next][1]]];
      draw(0);
    }
  };

  document.addEventListener("visibilitychange", loop);

  const show = (next: OverlayState, body: string, hintText = "") => {
    clearTimeout(leaveTimer);
    clearTimeout(hideTimer);
    state = next;
    pill.dataset.state = next === "pasted" ? "copied" : next;
    pill.dataset.leaving = "false";
    text.textContent = body;
    hint.textContent = hintText;
    requestAnimationFrame(() => (pill.dataset.shown = "true"));
    loop();
  };

  const hide = (afterMs = 0) => {
    clearTimeout(hideTimer);
    hideTimer = setTimeout(() => {
      pill.dataset.leaving = "true";
      leaveTimer = setTimeout(
        () => {
          state = "hidden";
          pill.dataset.state = "hidden";
          pill.dataset.shown = "false";
          pill.dataset.leaving = "false";
          text.textContent = "";
          hint.textContent = "";
        },
        reduced ? 0 : 220,
      );
    }, afterMs);
  };

  /** The words of take `s`; a newer take's words are not its own. */
  const words = (s: number) => (s === take ? tail(partialText) : "");

  return {
    el: pill,
    state: () => state,
    tone: () => tone,
    animating: () => raf !== 0,
    setModel: (id) => {
      label.textContent = modelLabel(id);
    },
    setReduced: (on) => {
      reduced = reduced || on;
      document.documentElement.classList.toggle("reduced", reduced);
      if (reduced) {
        cancelAnimationFrame(raf);
        raf = 0;
        setTone(tone);
      }
    },
    phase: (p) => {
      const next = toneFor(p);
      if (p === "Idle") {
        if (state === "recording" || state === "busy") hide(400);
        return;
      }
      if (next) setTone(next);
      if (p.Recording) {
        const same = state === "recording" && take === p.Recording.s;
        take = p.Recording.s;
        if (same) return; // a tap latched: the same take goes on
        partialText = "";
        target = 0;
        amp = 0;
        show("recording", "");
        draw(0);
        return;
      }
      if (p.Starting) return show("busy", "Starting");
      if (p.Transcribing) return show("busy", words(p.Transcribing.s) || "Transcribing");
      if (p.Cleaning) return show("busy", tail(p.Cleaning.text) || "Polishing");
      if (p.Delivering) return show("busy", words(p.Delivering.s) || "Pasting");
    },
    level: (rms) => {
      lastLevelAt = performance.now();
      target = levelToAmp(rms);
      if (reduced) {
        amp = target;
        draw(0);
      }
    },
    partial: (s, t) => {
      if (s !== take) return;
      partialText = t.trim(); // each partial is all the text so far
      if (state === "recording" || state === "busy") text.textContent = tail(partialText);
    },
    // The last take may end while the user talks again; the pill stays with the microphone.
    notice: (t) => {
      if (!t || state === "recording") return;
      show("failed", t);
      hide(3500);
    },
    delivered: (d) => {
      if (state === "recording") return;
      setTone("done");
      if (d.delivery.Copied) {
        show("copied", "Copied", opts.pasteHint ?? "Ctrl+V to paste");
        hide(2600);
      } else {
        show("pasted", "Pasted");
        hide(900);
      }
    },
  };
}
