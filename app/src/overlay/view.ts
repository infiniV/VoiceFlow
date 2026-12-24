import type { DeliveredEvent, Phase } from "@/lib/bindings";

export type OverlayState = "hidden" | "recording" | "busy" | "copied" | "pasted" | "failed";

const BARS = 5;
const BAR_W = 2;
const GAP = 2;
const H = 14;
const FRAME_MS = 1000 / 30;

export function modelLabel(id: string): string {
  const parts = id.toLowerCase().split(/[-_]/).filter(Boolean);
  if (parts.length < 2) return id.slice(0, 6);
  return `${parts[0].slice(0, 2)}·${parts[parts.length - 1]}`;
}

export function barHeights(amp: number): number[] {
  const a = Math.max(0, Math.min(1, amp));
  return Array.from({ length: BARS }, (_, i) => 3 + a * 11 * (1 - 0.18 * Math.abs(i - 2)));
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
  partial: (text: string) => void;
  delivered: (d: DeliveredEvent) => void;
  setModel: (id: string) => void;
  setReduced: (on: boolean) => void;
  state: () => OverlayState;
  el: HTMLElement;
};

export function createOverlay(root: HTMLElement, opts: { pasteHint?: string } = {}): Overlay {
  const pill = document.createElement("div");
  pill.className = "pill";
  pill.setAttribute("role", "status");
  pill.setAttribute("aria-live", "polite");
  pill.dataset.state = "hidden";
  pill.innerHTML =
    '<span class="dot"></span><span class="label"></span><span class="divider"></span><canvas class="meter"></canvas><span class="wave"><i></i><i></i><i></i></span><span class="text"></span><span class="hint"></span>';
  root.replaceChildren(pill);
  const label = pill.querySelector<HTMLElement>(".label")!;
  const canvas = pill.querySelector<HTMLCanvasElement>(".meter")!;
  const text = pill.querySelector<HTMLElement>(".text")!;
  const hint = pill.querySelector<HTMLElement>(".hint")!;
  const dpr = Math.max(1, Math.round(window.devicePixelRatio || 1));
  const W = BARS * BAR_W + (BARS - 1) * GAP;
  canvas.width = W * dpr;
  canvas.height = H * dpr;
  let ctx: CanvasRenderingContext2D | null = null;
  try {
    ctx = canvas.getContext("2d");
  } catch {
    ctx = null;
  }

  let state: OverlayState = "hidden";
  let reduced = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
  let target = 0;
  let amp = 0;
  let lastLevelAt = 0;
  let lastFrame = 0;
  let raf = 0;
  let hideTimer: ReturnType<typeof setTimeout> | undefined;
  let leaveTimer: ReturnType<typeof setTimeout> | undefined;
  let partialText = "";

  const draw = () => {
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, W, H);
    ctx.fillStyle = "rgba(250,250,250,0.92)";
    barHeights(amp).forEach((h, i) => {
      const y = (H - h) / 2;
      ctx!.beginPath();
      ctx!.roundRect(i * (BAR_W + GAP), y, BAR_W, h, 1);
      ctx!.fill();
    });
  };

  const tick = (now: number) => {
    raf = 0;
    if (state !== "recording") return;
    if (now - lastFrame >= FRAME_MS - 1) {
      lastFrame = now;
      if (now - lastLevelAt > 200) target *= 0.8;
      amp = reduced ? target : amp + (target - amp) * 0.45;
      draw();
    }
    raf = requestAnimationFrame(tick);
  };

  const loop = () => {
    if (!raf && state === "recording") raf = requestAnimationFrame(tick);
  };

  const show = (next: OverlayState, body: string, hintText = "") => {
    clearTimeout(leaveTimer);
    clearTimeout(hideTimer);
    state = next;
    pill.dataset.state = next === "pasted" ? "copied" : next;
    pill.dataset.leaving = "false";
    text.textContent = body;
    hint.textContent = hintText;
    requestAnimationFrame(() => (pill.dataset.shown = "true"));
    if (next === "recording") loop();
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

  return {
    el: pill,
    state: () => state,
    setModel: (id) => {
      label.textContent = modelLabel(id);
    },
    setReduced: (on) => {
      reduced = reduced || on;
      document.documentElement.classList.toggle("reduced", reduced);
    },
    phase: (p) => {
      if (p === "Idle") {
        if (state === "recording" || state === "busy") hide(400);
        return;
      }
      if (p.Recording) {
        partialText = "";
        target = 0;
        amp = 0;
        show("recording", "");
        draw();
        return;
      }
      if (p.Transcribing) return show("busy", tail(partialText) || "Transcribing");
      if (p.Cleaning) return show("busy", tail(p.Cleaning.text) || "Polishing");
      if (p.Delivering) return show("busy", tail(partialText) || "Pasting");
      if (p.Failed) {
        show("failed", p.Failed.message || "Dictation failed");
        hide(3500);
      }
    },
    level: (rms) => {
      lastLevelAt = performance.now();
      target = levelToAmp(rms);
      if (reduced) {
        amp = target;
        draw();
      }
    },
    partial: (t) => {
      partialText = partialText ? `${partialText} ${t.trim()}` : t.trim();
      if (state === "recording" || state === "busy") text.textContent = tail(partialText);
    },
    delivered: (d) => {
      if (d.delivery.Copied) {
        show("copied", "Copied", opts.pasteHint ?? "Ctrl+V to paste");
        hide(2600);
      } else {
        show("pasted", d.delivery.Typed ? "Typed" : "Pasted");
        hide(900);
      }
    },
  };
}
