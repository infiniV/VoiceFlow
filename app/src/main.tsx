import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@/styles/app.css";
import { App } from "@/dashboard/App";

async function boot() {
  if (import.meta.env.VITE_MOCK === "1") {
    const { installMocks } = await import("@/mock/install");
    installMocks();
  }
  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}

void boot();
