import { describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor } from "@testing-library/react";
import { callsOf, renderRoute } from "@/test/render";

describe("Home", () => {
  it("renders history, stats and the edits-per-100-words card", async () => {
    renderRoute("/");
    expect(await screen.findByText(/cooper net ease cluster/)).toBeInTheDocument();
    expect(await screen.findByText("2.4")).toBeInTheDocument();
    expect(screen.getByText("Edits per 100 words")).toBeInTheDocument();
    expect(screen.getByText("18,406")).toBeInTheDocument();
  });

  it("filters by search", async () => {
    const { calls } = renderRoute("/");
    await screen.findByText(/cooper net ease cluster/);
    fireEvent.change(screen.getByLabelText("Search dictations"), { target: { value: "quarterly" } });
    await waitFor(() => expect(screen.queryByText(/cooper net ease cluster/)).not.toBeInTheDocument());
    expect(screen.getByText(/quarterly numbers/)).toBeInTheDocument();
    expect(callsOf(calls, "historyList").at(-1)?.args).toMatchObject({ query: { search: "quarterly" } });
  });

  it("inline edit calls history_edit and toasts what was learned, with undo", async () => {
    const { calls } = renderRoute("/");
    fireEvent.click(await screen.findByText(/cooper net ease cluster/));
    const box = screen.getByLabelText("Edit dictation");
    fireEvent.change(box, { target: { value: "Can you deploy the Kubernetes cluster before the standup tomorrow?" } });
    fireEvent.click(screen.getByRole("button", { name: /Save and learn/ }));
    expect(await screen.findByText(/“Kubernetes”/)).toBeInTheDocument();
    expect(screen.getByText(/was “cooper net ease”/)).toBeInTheDocument();
    expect(callsOf(calls, "historyEdit")[0].args).toEqual({ id: 12, fin: "Can you deploy the Kubernetes cluster before the standup tomorrow?" });
    fireEvent.click(screen.getByRole("button", { name: "Undo" }));
    await waitFor(() => expect(callsOf(calls, "dictionarySetStatus")[0]?.args).toMatchObject({ status: "Rejected" }));
  });
});
