import { describe, expect, it } from "vitest";
import { act, fireEvent, screen, within } from "@testing-library/react";
import { events } from "@/lib/bindings";
import { callsOf, renderRoute } from "@/test/render";

describe("Models", () => {
  it("says what the loaded model runs on", async () => {
    renderRoute("/settings/model");
    expect(await screen.findByText(/Running on your graphics card \(NVIDIA GeForce RTX 3060 Laptop GPU\)/)).toBeInTheDocument();
    expect(screen.getByTestId("engine-backend")).toHaveTextContent("Parakeet TDT 0.6B v3: Running on your graphics card");
  });

  it("says the processor when the engine runs on the CPU", async () => {
    renderRoute("/settings/model", { override: { engineInfo: () => ({ model: "parakeet-tdt-0.6b-v3", backend: "cpu", load_ms: 1 }) } });
    expect(await screen.findByText(/Running on the processor/)).toBeInTheDocument();
  });

  it("renders the catalog with statuses", async () => {
    renderRoute("/settings/model");
    expect(await screen.findByText("Parakeet TDT 0.6B v3")).toBeInTheDocument();
    expect(screen.getByText("In use")).toBeInTheDocument();
    expect(screen.getByText(/checksum mismatch/)).toBeInTheDocument();
    expect(screen.getByRole("progressbar", { name: /Whisper Large v3 Turbo/ })).toBeInTheDocument();
  });

  it("labels model families for display", async () => {
    renderRoute("/settings/model");
    const row = await screen.findByTestId("model-qwen3-asr-0.6b-q8");
    expect(within(row).getByText(/, Qwen3-ASR, /)).toBeInTheDocument();
    expect(within(screen.getByTestId("model-cohere-transcribe-2b")).getByText(/, Cohere Transcribe, /)).toBeInTheDocument();
  });

  it("downloads a model and follows model events", async () => {
    const { calls } = renderRoute("/settings/model");
    const row = await screen.findByTestId("model-whisper-base-en");
    fireEvent.click(within(row).getByRole("button", { name: /Download/ }));
    await act(async () => {
      await events.modelEvent.emit({ id: "whisper-base-en", status: { Downloading: { done: 74_000_000, total: 148_000_000, bps: 20_000_000 } } });
    });
    expect(callsOf(calls, "downloadModel")[0].args).toEqual({ id: "whisper-base-en" });
    const bar = await within(row).findByRole("progressbar");
    expect(bar).toHaveAttribute("aria-valuenow", "50");
    expect(within(row).getByText(/50%/)).toBeInTheDocument();
  });
});
