import { describe, expect, it } from "vitest";
import { fireEvent, screen, within } from "@testing-library/react";
import { callsOf, renderRoute } from "@/test/render";

describe("Words", () => {
  it("renders every tab with its entries", async () => {
    renderRoute("/words");
    expect(await screen.findByText("PipeWire")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("tab", { name: /Is this right/ }));
    expect(await screen.findByText("Parakeet")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("tab", { name: /Learned/ }));
    expect(await screen.findByText("Hyprland")).toBeInTheDocument();
    expect(screen.getByText("tauri-specta")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("tab", { name: /Turned down/ }));
    expect(await screen.findByText("gonna")).toBeInTheDocument();
  });

  it("promotes a candidate and undoes an auto-learned entry", async () => {
    const { calls } = renderRoute("/words");
    await screen.findByText("PipeWire");
    fireEvent.click(screen.getByRole("tab", { name: /Is this right/ }));
    const row = (await screen.findByText("Parakeet")).closest("li")!;
    fireEvent.click(within(row).getByRole("button", { name: "Yes, use it" }));
    await screen.findByText(/Added/);
    expect(callsOf(calls, "dictionarySetStatus").at(-1)?.args).toEqual({ id: 6, status: "Active" });

    fireEvent.click(screen.getByRole("tab", { name: /Learned/ }));
    const learned = (await screen.findByText("Hyprland")).closest("li")!;
    fireEvent.click(within(learned).getByRole("button", { name: "Unlearn" }));
    await screen.findByText(/Unlearned/);
    expect(callsOf(calls, "dictionarySetStatus").at(-1)?.args).toEqual({ id: 4, status: "Rejected" });
  });

  it("adds a manual entry", async () => {
    const { calls } = renderRoute("/words");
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
