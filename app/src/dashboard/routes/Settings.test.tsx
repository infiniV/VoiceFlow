import { describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { callsOf, renderRoute } from "@/test/render";
import { settingsFixture } from "@/mock/fixtures";
import { fields } from "@/dashboard/routes/settingsFields";
import { keyFromEvent, normalizeChord } from "@/dashboard/components/ChordInput";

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

  it("asks before a shorter retention deletes entries (Handy #1262)", async () => {
    const { calls, container } = renderRoute("/settings", { override: { historyRetentionPreview: () => 4 } });
    await screen.findByRole("heading", { name: "Hotkeys" });
    const row = container.querySelector('[data-field="history.retention"]') as HTMLElement;
    fireEvent.change(within(row).getByRole("combobox"), { target: { value: "Days7" } });
    expect(await within(row).findByText(/This will delete 4 dictations/)).toBeInTheDocument();
    expect(callsOf(calls, "historyRetentionPreview")[0].args).toEqual({ retention: "Days7" });
    expect(callsOf(calls, "setSettings")).toHaveLength(0);
    fireEvent.click(within(row).getByRole("button", { name: "Cancel" }));
    expect(within(row).queryByText(/This will delete/)).not.toBeInTheDocument();
    expect(callsOf(calls, "setSettings")).toHaveLength(0);
    fireEvent.change(within(row).getByRole("combobox"), { target: { value: "Days30" } });
    fireEvent.click(await within(row).findByRole("button", { name: "Delete 4" }));
    await waitFor(() => expect(callsOf(calls, "setSettings")).toHaveLength(1));
    expect((callsOf(calls, "setSettings")[0].args as { settings: ReturnType<typeof settingsFixture> }).settings.history.retention).toBe("Days30");
    fireEvent.change(within(row).getByRole("combobox"), { target: { value: "Forever" } });
    await waitFor(() => expect(callsOf(calls, "setSettings")).toHaveLength(2));
    expect(callsOf(calls, "historyRetentionPreview")).toHaveLength(2);
  });

  it("captures chords in normalized order", () => {
    const keys = [keyFromEvent({ key: "Meta", code: "MetaLeft" }), keyFromEvent({ key: "Control", code: "ControlLeft" }), keyFromEvent({ key: "K", code: "KeyK" })];
    expect(normalizeChord(keys.filter((k) => k !== null))).toEqual(["Ctrl", "Super", { Char: "k" }]);
    expect(keyFromEvent({ key: "F9", code: "F9" })).toEqual({ F: 9 });
  });
});
