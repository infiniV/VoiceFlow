import "./overlay.css";
import { commands, events } from "@/lib/bindings";
import { createOverlay } from "./view";

async function boot() {
  if (import.meta.env.VITE_MOCK === "1") {
    const { installMocks } = await import("@/mock/install");
    installMocks();
  }
  const mac = navigator.userAgent.includes("Mac");
  const overlay = createOverlay(document.getElementById("root")!, { pasteHint: mac ? "⌘V to paste" : "Ctrl+V to paste" });
  await Promise.all([
    events.phaseEvent.listen((e) => overlay.phase(e.payload)),
    events.levelEvent.listen((e) => overlay.level(e.payload.rms)),
    events.partialEvent.listen((e) => overlay.partial(e.payload.s, e.payload.text)),
    events.deliveredEvent.listen((e) => overlay.delivered(e.payload)),
    events.takeEvent.listen((e) => overlay.notice(e.payload.notice ?? null)),
  ]);
  commands
    .getSettings()
    .then((s) => {
      overlay.setModel(s.stt.model);
      overlay.setReduced(s.ui.reduced_motion);
    })
    .catch(() => {});
  if (import.meta.env.VITE_MOCK === "1") {
    const { runDemo } = await import("./demo");
    runDemo(overlay);
  }
}

void boot();
