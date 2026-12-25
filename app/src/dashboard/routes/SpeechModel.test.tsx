import { describe, expect, it } from "vitest";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { events } from "@/lib/bindings";
import { modelsFixture } from "@/mock/fixtures";
import { callsOf, renderRoute } from "@/test/render";

const names = (list: HTMLElement) => within(list).getAllByRole("listitem").map((li) => li.querySelector("p")!.textContent);

describe("Speech model", () => {
  it("offers four, by what they are good for, and keeps the rest folded", async () => {
    renderRoute("/settings/model");
    expect(names(await screen.findByRole("list", { name: "Suggested models" }))).toEqual(["Recommended", "Smaller", "Most accurate", "Most languages"]);
    expect(screen.getByText("Cohere Transcribe 2 Nano. 14 languages. 528 MB.")).toBeInTheDocument();
    expect(screen.getByText("Every model").closest("details")).not.toHaveAttribute("open");
    expect(screen.queryByText(/Silero/)).not.toBeInTheDocument();
  });

  it("puts the model in use among the first, whichever it is", async () => {
    renderRoute("/settings/model", { override: { listModels: () => modelsFixture().map((m) => ({ ...m, status: m.spec.id === "parakeet-110m-q8" ? "Ready" : m.status, selected: m.spec.id === "parakeet-110m-q8" })) } });
    const row = await screen.findByTestId("model-parakeet-110m-q8");
    expect(row.closest("details")).toBeNull();
    expect(within(row).getByText("In use")).toBeInTheDocument();
  });

  it("says what the model runs on", async () => {
    renderRoute("/settings/model");
    expect(await screen.findByTestId("engine-backend")).toHaveTextContent("Running on your graphics card (NVIDIA GeForce RTX 3060 Laptop GPU)");
  });

  it("downloads a model, follows it, and stops it", async () => {
    const { calls } = renderRoute("/settings/model");
    const row = await screen.findByTestId("model-cohere-2-nano-q4");
    fireEvent.click(within(row).getByRole("button", { name: "Download Cohere Transcribe 2 Nano (small)" }));
    expect(callsOf(calls, "downloadModel")[0].args).toEqual({ id: "cohere-2-nano-q4" });
    await act(() => events.modelEvent.emit({ id: "cohere-2-nano-q4", status: { Downloading: { done: 100_000_000, total: 400_000_000, bps: 20_000_000 } } }));
    expect(await within(row).findByRole("progressbar")).toHaveAttribute("aria-valuenow", "25");
    expect(within(row).getByText("100 of 400 MB, 15s left")).toBeInTheDocument();
    fireEvent.click(within(row).getByRole("button", { name: /^Stop/ }));
    await waitFor(() => expect(within(row).getByRole("button", { name: /^Download/ })).toBeInTheDocument());
  });

  it("says what went wrong with a download", async () => {
    renderRoute("/settings/model");
    const row = await screen.findByTestId("model-qwen3-asr-0.6b-q8");
    expect(within(row).getByText(/The download failed/)).toBeInTheDocument();
    expect(within(row).getByRole("button", { name: /^Try again/ })).toBeInTheDocument();
  });

  it("offers no download while VoiceFlow stays offline, and says why", async () => {
    renderRoute("/settings/model", { settings: { general: { offline: true } } });
    const row = await screen.findByTestId("model-cohere-2-nano-q4");
    expect(await screen.findByText(/“Stay offline” is on, so no speech model can be downloaded/)).toBeInTheDocument();
    expect(within(row).getByText("No download while offline")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^(Download|Try again)/ })).not.toBeInTheDocument();
  });

  it("asks before it deletes a model", async () => {
    const { calls } = renderRoute("/settings/model");
    const row = await screen.findByTestId("model-parakeet-v3-q8");
    fireEvent.click(within(row).getByRole("button", { name: "Delete Parakeet TDT 0.6B v3" }));
    expect(callsOf(calls, "deleteModel")).toHaveLength(0);
    fireEvent.click(within(row).getByRole("button", { name: "Delete 740 MB" }));
    await waitFor(() => expect(callsOf(calls, "deleteModel")[0].args).toEqual({ id: "parakeet-v3-q8" }));
  });
});
