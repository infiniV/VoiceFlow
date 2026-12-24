import { describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor } from "@testing-library/react";
import { callsOf, renderRoute } from "@/test/render";

const LAST = "Can you deploy the cooper net ease cluster before the standup tomorrow?";
const FIXED = "Can you deploy the Kubernetes cluster before the standup tomorrow?";

describe("FixLast", () => {
  it("renders the last dictation, focused, and Enter applies the fix", async () => {
    const { calls } = renderRoute("/fix");
    const box = (await screen.findByLabelText("Fix last dictation")) as HTMLTextAreaElement;
    expect(box.value).toBe(LAST);
    await waitFor(() => expect(document.activeElement).toBe(box));
    expect(callsOf(calls, "historyList")[0].args).toEqual({ query: { search: null, offset: 0, limit: 1 } });
    fireEvent.change(box, { target: { value: FIXED } });
    fireEvent.keyDown(box, { key: "Enter" });
    await waitFor(() => expect(callsOf(calls, "fixLastApply")[0]?.args).toEqual({ id: 12, fin: FIXED }));
    expect((await screen.findAllByText(/“Kubernetes”/)).length).toBeGreaterThan(0);
    expect(callsOf(calls, "suggestionAnswer")).toHaveLength(0);
    fireEvent.click(screen.getByRole("button", { name: "No" }));
    await waitFor(() => expect(callsOf(calls, "suggestionAnswer")[0]?.args).toMatchObject({ yes: false }));
  });

  it("multi-line text needs Ctrl+Enter", async () => {
    const { calls } = renderRoute("/fix");
    const box = await screen.findByLabelText("Fix last dictation");
    fireEvent.change(box, { target: { value: "line one\nline two" } });
    fireEvent.keyDown(box, { key: "Enter" });
    expect(callsOf(calls, "fixLastApply")).toHaveLength(0);
    fireEvent.keyDown(box, { key: "Enter", ctrlKey: true });
    await waitFor(() => expect(callsOf(calls, "fixLastApply")[0]?.args).toEqual({ id: 12, fin: "line one\nline two" }));
  });

  it("shows the empty state with no history", async () => {
    renderRoute("/fix", { override: { historyList: () => ({ items: [], total: 0 }) } });
    expect(await screen.findByText("Nothing to fix yet")).toBeInTheDocument();
  });

  it("Esc navigates away", async () => {
    renderRoute("/fix");
    await screen.findByLabelText("Fix last dictation");
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(screen.queryByLabelText("Fix last dictation")).not.toBeInTheDocument());
    expect(await screen.findByText(/cooper net ease cluster/)).toBeInTheDocument();
  });
});
