import { describe, expect, it } from "vitest";
import { fireEvent, screen, within } from "@testing-library/react";
import { callsOf, renderRoute } from "@/test/render";

describe("Dictionary", () => {
  it("renders every tab with its entries", async () => {
    renderRoute("/dictionary");
    expect(await screen.findByText("PipeWire")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("tab", { name: /Candidates/ }));
    expect(await screen.findByText("Parakeet")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("tab", { name: /Auto-learned/ }));
    expect(await screen.findByText("Hyprland")).toBeInTheDocument();
    expect(screen.getByText("tauri-specta")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("tab", { name: /Rejected/ }));
    expect(await screen.findByText("gonna")).toBeInTheDocument();
  });

  it("promotes a candidate and undoes an auto-learned entry", async () => {
    const { calls } = renderRoute("/dictionary");
    await screen.findByText("PipeWire");
    fireEvent.click(screen.getByRole("tab", { name: /Candidates/ }));
    const row = (await screen.findByText("Parakeet")).closest("div.flex-wrap")!.parentElement!.parentElement!;
    fireEvent.click(within(row).getByRole("button", { name: "Promote" }));
    await screen.findByText(/Promoted/);
    expect(callsOf(calls, "dictionarySetStatus").at(-1)?.args).toEqual({ id: 6, status: "Active" });

    fireEvent.click(screen.getByRole("tab", { name: /Auto-learned/ }));
    const learned = (await screen.findByText("Hyprland")).closest("div.flex-wrap")!.parentElement!.parentElement!;
    fireEvent.click(within(learned).getByRole("button", { name: /Undo/ }));
    await screen.findByText(/Unlearned/);
    expect(callsOf(calls, "dictionarySetStatus").at(-1)?.args).toEqual({ id: 4, status: "Rejected" });
  });

  it("adds a manual entry", async () => {
    const { calls } = renderRoute("/dictionary");
    await screen.findByText("PipeWire");
    fireEvent.change(screen.getByPlaceholderText("Kubernetes"), { target: { value: "Kubernetes" } });
    fireEvent.change(screen.getByPlaceholderText(/cooper net ease/), { target: { value: "cooper net ease" } });
    fireEvent.click(screen.getByRole("button", { name: /Add/ }));
    expect(await screen.findByText("Kubernetes")).toBeInTheDocument();
    const args = callsOf(calls, "dictionaryUpsert")[0].args as { entry: { id: number; heard_as: string[] } };
    expect(args.entry.id).toBe(0);
    expect(args.entry.heard_as).toEqual(["cooper net ease"]);
  });
});
