import { describe, expect, it } from "vitest";
import { fireEvent, screen, within } from "@testing-library/react";
import { callsOf, renderRoute } from "@/test/render";

describe("Dictionary", () => {
  it("renders every tab with its entries", async () => {
    renderRoute("/dictionary");
    expect(await screen.findByText("PipeWire")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("tab", { name: /Suggested/ }));
    expect(await screen.findByText("“Parakeet”")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("tab", { name: /^Learned/ }));
    expect(await screen.findByText("Hyprland")).toBeInTheDocument();
    expect(screen.queryByText("tauri-specta")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("tab", { name: /Rejected/ }));
    expect(await screen.findByText("gonna")).toBeInTheDocument();
  });

  it("answers suggestions with yes or no and undoes a learned word", async () => {
    const { calls } = renderRoute("/dictionary");
    await screen.findByText("PipeWire");
    fireEvent.click(screen.getByRole("tab", { name: /Suggested/ }));
    fireEvent.click(await screen.findByRole("button", { name: "Yes, always write Parakeet for para keet" }));
    await screen.findByText("From now on “para keet” becomes “Parakeet”.");
    expect(callsOf(calls, "suggestionAnswer").at(-1)?.args).toEqual({ id: 52, yes: true });
    fireEvent.click(screen.getByRole("button", { name: "No, keep tauri specta" }));
    await screen.findByText("“tauri specta” stays as it is.");
    expect(callsOf(calls, "suggestionAnswer").at(-1)?.args).toEqual({ id: 51, yes: false });
    expect(await screen.findByText("No suggestions")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("tab", { name: /^Learned/ }));
    expect(await screen.findByText("Parakeet")).toBeInTheDocument();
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
