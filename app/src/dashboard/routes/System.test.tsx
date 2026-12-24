import { describe, expect, it, vi } from "vitest";
import { fireEvent, screen } from "@testing-library/react";
import { renderRoute } from "@/test/render";

describe("System check", () => {
  it("renders capability rows and copies a snippet", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    renderRoute("/system");
    expect(await screen.findByText("Wayland · Hyprland")).toBeInTheDocument();
    expect(screen.getByText("Uinput fallback")).toBeInTheDocument();
    expect(screen.getByText("needs root")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /How autostart works/ })).toHaveAttribute("target", "_blank");
    expect(screen.getByRole("button", { name: /Add a provider/ })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Copy: Add to hyprland.conf" }));
    expect(writeText).toHaveBeenCalledWith(expect.stringContaining("windowrule = nofocus"));
    expect(await screen.findByText("Copied")).toBeInTheDocument();
  });

  it("never wraps snippet lines: they scroll sideways", async () => {
    renderRoute("/system");
    await screen.findByText("Wayland · Hyprland");
    const snippets = screen.getAllByTestId("snippet");
    expect(snippets.length).toBeGreaterThan(0);
    for (const pre of snippets) {
      expect(pre).toHaveClass("whitespace-pre", "overflow-x-auto");
      expect(pre.className).not.toMatch(/pre-wrap|break-/);
    }
  });

  it("shows what the speech model runs on", async () => {
    renderRoute("/system");
    expect(await screen.findByText("Running on your graphics card (NVIDIA GeForce RTX 3060 Laptop GPU)")).toBeInTheDocument();
  });
});
