import "./overlay.css";
import { connect } from "./connect";
import { createOverlay } from "./view";

async function boot() {
  if (import.meta.env.VITE_MOCK === "1") {
    const { installMocks } = await import("@/mock/install");
    installMocks();
    const { playTake } = await import("@/mock/pill");
    playTake();
  }
  // The pill's first words must not wait for the font.
  void Promise.all([document.fonts.load("500 15px Jost"), document.fonts.load("600 13px Jost")]);
  await connect(createOverlay(document.getElementById("root")!));
}

boot().catch((e) => console.error("overlay", e));
