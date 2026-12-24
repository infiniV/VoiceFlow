import { describe, expect, it, vi } from "vitest";
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { events } from "@/lib/bindings";
import type { CapabilityReport_Serialize } from "@/lib/bindings";
import { callsOf, renderRoute } from "@/test/render";
import { desktopFixture } from "@/mock/fixtures";

/** What the app really says on each desktop: the golden files of `report` in vf-platform. */
const golden = import.meta.glob<CapabilityReport_Serialize>("../../../../crates/vf-platform/tests/golden/*.json", { eager: true, import: "default" });
const reports = Object.entries(golden).map(([path, report]) => ({ desktop: path.replace(/^.*\/|\.json$/g, ""), report }));

/** Words that mean nothing to somebody who does not program. A command, a file name or a program to install may need one. */
const JARGON = /layer.?shell|virtual.?keyboard|data-control|uinput|inject|compositor|xwayland|\bxembed|StatusNotifier|\bportal\b|\bAPI\b|\bbind(s|ing)?\b|\bbackend\b|chord|hotkey|loopback|keystroke|capabilit/i;

function clipboard() {
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  return writeText;
}

describe("This computer", () => {
  it("has a report from every desktop", () => expect(reports.map((r) => r.desktop).sort()).toEqual(["gnome", "gnome-asks", "hyprland", "hyprland-0.56", "hyprland-0.56-refused", "hyprland-0.57", "kde", "macos", "macos-blocked", "sway", "windows", "x11"]));

  it.each(reports)("speaks plainly on $desktop", async ({ report }) => {
    const { container } = renderRoute("/settings/computer", { override: { getCapabilities: () => report } });
    await screen.findByText("Pasting");
    for (const pre of container.querySelectorAll("pre")) pre.remove();
    expect(container.querySelector("main")!.textContent).not.toMatch(JARGON);
    for (const r of report.rows) expect(container.querySelector(`[data-check="${r.capability}"]`), r.capability).not.toBeNull();
  });

  const on = (desktop: string) => reports.find((r) => r.desktop === desktop)!.report;

  it("opens the page of System Settings that a permission is on, and says when it can't", async () => {
    let refuse = false;
    const openSystemSettings = vi.fn(() => {
      if (refuse) throw { code: "settings", message: "System Settings didn't open." };
      return null;
    });
    renderRoute("/settings/computer", { override: { getCapabilities: () => on("macos-blocked"), openSystemSettings } });
    const [button] = await screen.findAllByRole("button", { name: "Open System Settings" });
    fireEvent.click(button);
    await waitFor(() => expect(openSystemSettings).toHaveBeenCalledWith({ pane: "Privacy_Accessibility" }));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    refuse = true;
    fireEvent.click(button);
    expect(await screen.findByRole("alert")).toHaveTextContent("System Settings didn't open.");
  });

  it("calls macOS a beta, and nothing else", async () => {
    const { unmount } = renderRoute("/settings/computer", { override: { getCapabilities: () => on("macos") } });
    expect(await screen.findByText(/on macOS \(beta\)/)).toBeInTheDocument();
    unmount();
    renderRoute("/settings/computer", { override: { getCapabilities: () => on("windows") } });
    expect(await screen.findByText(/on Windows/)).toBeInTheDocument();
    expect(screen.queryByText(/beta/)).not.toBeInTheDocument();
  });

  it("asks the desktop for permission to paste, and says what came of it", async () => {
    const answers = [false, true];
    const { calls } = renderRoute("/settings/computer", { override: { getCapabilities: () => desktopFixture("asks"), allowPaste: () => answers.shift()! } });
    const ask = await screen.findByRole("button", { name: "Allow pasting" });
    fireEvent.click(ask);
    expect(await screen.findByText(/didn't allow it/)).toBeInTheDocument();
    fireEvent.click(ask);
    expect(await screen.findByText(/VoiceFlow can paste now/)).toBeInTheDocument();
    expect(callsOf(calls, "allowPaste")).toHaveLength(2);
  });

  it("names the microphone and what the speech model runs on", async () => {
    renderRoute("/settings/computer");
    expect(await screen.findByText("PipeWire Sound Server.")).toBeInTheDocument();
    expect(await screen.findByText("Running on your graphics card (NVIDIA GeForce RTX 3060 Laptop GPU)")).toBeInTheDocument();
  });

  it("follows the speech model to another processor", async () => {
    let backend = "vulkan:NVIDIA GeForce RTX 3060 Laptop GPU";
    renderRoute("/settings/computer", { override: { engineInfo: () => ({ model: "cohere-2-nano-q8", backend, load_ms: 1 }) } });
    await screen.findByText(/graphics card/);
    backend = "cpu";
    await act(() => events.modelEvent.emit({ id: "cohere-2-nano-q8", status: "Ready" }));
    await waitFor(() => expect(screen.queryByText(/graphics card/)).not.toBeInTheDocument());
  });

  it("says when the chosen microphone is gone", async () => {
    const { settingsFixture } = await import("@/mock/fixtures");
    renderRoute("/settings/computer", { override: { getSettings: () => ({ ...settingsFixture(), audio: { input: "usb-gone", cues: true } }) } });
    expect(await screen.findByText(/isn't connected/)).toBeInTheDocument();
  });

  it("copies a command, whose lines scroll and never wrap", async () => {
    const writeText = clipboard();
    renderRoute("/settings/computer");
    fireEvent.click(await screen.findByRole("button", { name: /^Copy: Add to/ }));
    expect(writeText).toHaveBeenCalledWith(expect.stringContaining("hl.bind"));
    expect(await screen.findByText("Copied")).toBeInTheDocument();
    for (const pre of screen.getAllByTestId("snippet")) {
      expect(pre).toHaveClass("whitespace-pre", "overflow-x-auto");
      expect(pre.className).not.toMatch(/pre-wrap|break-/);
    }
  });

  it("copies details for a bug report without paths, device names or keys", async () => {
    const writeText = clipboard();
    renderRoute("/settings/computer");
    await screen.findByText("PipeWire Sound Server.");
    await screen.findByText(/NVIDIA/);
    fireEvent.click(await screen.findByRole("button", { name: "Copy details for a bug report" }));
    await waitFor(() => expect(writeText).toHaveBeenCalled());
    const text = writeText.mock.calls[0][0] as string;
    expect(text).toMatch(/VoiceFlow 2\.0\.0/);
    expect(text).toMatch(/Hyprland/);
    expect(text).toMatch(/hotkey: Degraded, Portal/);
    expect(text).not.toMatch(/\/home|PipeWire Sound|Yeti|CTRL|Super/);
  });
});
