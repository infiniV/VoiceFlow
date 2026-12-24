import { events } from "@/lib/bindings";
import type { Overlay } from "./view";

const words = "Can you deploy the Kubernetes cluster before the standup tomorrow".split(" ");

export function runDemo(overlay: Overlay): void {
  const params = new URLSearchParams(location.search);
  const demo = params.get("demo") ?? "cycle";
  if (params.has("backdrop")) document.body.style.background = params.get("backdrop") === "light" ? "#e4e4e7" : "#27272a";
  let t = 0;
  setInterval(() => {
    if (overlay.state() !== "recording") return;
    t += 1;
    void events.levelEvent.emit({ rms: 0.04 + Math.abs(Math.sin(t / 3)) * 0.18 });
  }, 33);
  const s = 1;
  const recording = () => events.phaseEvent.emit({ Recording: { s, mode: "Hold", since_ms: Date.now() } });
  const run = async (state: string) => {
    if (state === "recording") {
      await recording();
      await events.partialEvent.emit({ s, text: words.slice(0, 7).join(" ") });
    } else if (state === "transcribing") {
      await recording();
      await events.partialEvent.emit({ s, text: words.slice(0, 7).join(" ") });
      await events.phaseEvent.emit({ Transcribing: { s } });
    } else if (state === "delivering") {
      await recording();
      await events.partialEvent.emit({ s, text: words.slice(0, 7).join(" ") });
      await events.phaseEvent.emit({ Delivering: { s } });
    } else if (state === "copied") {
      await events.deliveredEvent.emit({ text: words.join(" "), delivery: { Copied: { reason: "No focused field" } } });
    } else if (state === "pasted") {
      await events.deliveredEvent.emit({ text: words.join(" "), delivery: { Pasted: { method: "VirtualKeyboard" } } });
    } else if (state === "failed") {
      await events.takeEvent.emit({ id: 1, outcome: { Failed: { error: "" } }, notice: "Dictation failed. Try again from history." });
    }
  };
  if (demo !== "cycle") {
    void run(demo);
    if (demo === "copied" || demo === "failed" || demo === "pasted") setInterval(() => void run(demo), 2000);
    return;
  }
  const loop = async () => {
    await recording();
    for (let i = 1; i <= words.length; i += 3) {
      await new Promise((r) => setTimeout(r, 700));
      await events.partialEvent.emit({ s, text: words.slice(i - 1, i + 2).join(" ") });
    }
    await events.phaseEvent.emit({ Transcribing: { s } });
    await new Promise((r) => setTimeout(r, 900));
    await events.phaseEvent.emit({ Delivering: { s } });
    await new Promise((r) => setTimeout(r, 300));
    await events.phaseEvent.emit("Idle");
    await events.deliveredEvent.emit({ text: words.join(" "), delivery: { Copied: { reason: "No focused field" } } });
    await new Promise((r) => setTimeout(r, 3500));
    void loop();
  };
  void loop();
}
