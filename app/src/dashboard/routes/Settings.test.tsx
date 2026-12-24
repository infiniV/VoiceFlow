import { describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { callsOf, renderRoute } from "@/test/render";
import { settingsFixture } from "@/mock/fixtures";
import { fields } from "@/dashboard/routes/settingsFields";
import { keyFromEvent, normalizeChord } from "@/dashboard/routes/Settings";

function leafPaths(obj: Record<string, unknown>, prefix = ""): string[] {
  return Object.entries(obj).flatMap(([k, v]) => {
    const path = prefix ? `${prefix}.${k}` : k;
    if (fields.some((f) => f.path === path)) return [path];
    if (v !== null && typeof v === "object" && !Array.isArray(v)) return leafPaths(v as Record<string, unknown>, path);
    return [path];
  });
}

describe("Settings field table (R50)", () => {
  it("covers every Settings leaf exactly once", () => {
    const leaves = leafPaths(settingsFixture()).filter((p) => p !== "version");
    const tablePaths = fields.map((f) => f.path);
    expect(new Set(tablePaths).size).toBe(tablePaths.length);
    expect([...tablePaths].sort()).toEqual([...leaves].sort());
  });

  it("renders a control for every field", async () => {
    const { container } = renderRoute("/settings");
    await screen.findByRole("heading", { name: "Hotkeys" });
    for (const f of fields) expect(container.querySelector(`[data-field="${f.path}"]`), f.path).not.toBeNull();
  });

  it("saves the full document when a switch flips", async () => {
    const { calls, container } = renderRoute("/settings");
    await screen.findByRole("heading", { name: "Hotkeys" });
    const row = container.querySelector('[data-field="text.fillers"]') as HTMLElement;
    fireEvent.click(within(row).getByRole("switch"));
    await waitFor(() => expect(callsOf(calls, "setSettings")).toHaveLength(1));
    const sent = (callsOf(calls, "setSettings")[0].args as { settings: ReturnType<typeof settingsFixture> }).settings;
    expect(sent.text.fillers).toBe(false);
    expect(sent.hotkeys.hold).toEqual(["Ctrl", "Super"]);
    expect(sent.meetings.auto_transcribe).toBe(true);
  });

  it("captures chords in normalized order", () => {
    const keys = [keyFromEvent({ key: "Meta", code: "MetaLeft" }), keyFromEvent({ key: "Control", code: "ControlLeft" }), keyFromEvent({ key: "K", code: "KeyK" })];
    expect(normalizeChord(keys.filter((k) => k !== null))).toEqual(["Ctrl", "Super", { Char: "k" }]);
    expect(keyFromEvent({ key: "F9", code: "F9" })).toEqual({ F: 9 });
  });
});
