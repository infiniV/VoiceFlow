import { describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor } from "@testing-library/react";
import { callsOf, renderRoute } from "@/test/render";
import { wordDiff } from "@/dashboard/routes/Home";
import { historyFixture, metricsFixture, statsFixture } from "@/mock/fixtures";

describe("Dictation", () => {
  it("renders history, stats and the edits per 100 words", async () => {
    renderRoute("/");
    expect(await screen.findByText(/cooper net ease cluster/)).toBeInTheDocument();
    const history = historyFixture();
    expect(await screen.findByText(metricsFixture(history).edits_per_100_words!.toFixed(1))).toBeInTheDocument();
    expect(screen.getByText("Edits per 100 words")).toBeInTheDocument();
    expect(screen.getByText(statsFixture(history).words.toLocaleString())).toBeInTheDocument();
  });

  it("filters by search", async () => {
    const { calls } = renderRoute("/");
    await screen.findByText(/cooper net ease cluster/);
    fireEvent.change(screen.getByLabelText("Find something you said"), { target: { value: "quarterly" } });
    await waitFor(() => expect(screen.queryByText(/cooper net ease cluster/)).not.toBeInTheDocument());
    expect(screen.getByText(/quarterly numbers/)).toBeInTheDocument();
    expect(callsOf(calls, "historyList").at(-1)?.args).toMatchObject({ query: { search: "quarterly" } });
  });

  it("inline edit calls history_edit and asks before learning the fix", async () => {
    const { calls } = renderRoute("/");
    await screen.findByText(/cooper net ease cluster/);
    fireEvent.click(screen.getByRole("button", { name: "Fix a word" }));
    const box = screen.getByLabelText("Fix this dictation");
    fireEvent.change(box, { target: { value: "Can you deploy the Kubernetes cluster before the standup tomorrow?" } });
    fireEvent.click(screen.getByRole("button", { name: /Save and learn/ }));
    expect(await screen.findByText(/“Kubernetes”/)).toBeInTheDocument();
    expect(screen.getByText(/for “cooper net ease”\?/)).toBeInTheDocument();
    expect(callsOf(calls, "historyEdit")[0].args).toEqual({ id: 12, fin: "Can you deploy the Kubernetes cluster before the standup tomorrow?" });
    expect(callsOf(calls, "suggestionAnswer")).toHaveLength(0);
    fireEvent.click(screen.getByRole("button", { name: "Yes" }));
    expect(await screen.findByText("From now on “cooper net ease” becomes “Kubernetes”.")).toBeInTheDocument();
    expect(callsOf(calls, "suggestionAnswer")[0]?.args).toMatchObject({ yes: true });
  });

  it("star toggles saved through history_set_saved", async () => {
    const { calls } = renderRoute("/");
    await screen.findByText(/cooper net ease cluster/);
    expect(screen.getAllByRole("button", { name: "Unstar" })).toHaveLength(1);
    fireEvent.click(screen.getAllByRole("button", { name: "Star" })[0]);
    await waitFor(() => expect(callsOf(calls, "historySetSaved")[0]?.args).toEqual({ id: 12, saved: true }));
    expect(screen.getAllByRole("button", { name: "Unstar" })).toHaveLength(2);
    fireEvent.click(screen.getAllByRole("button", { name: "Unstar" })[0]);
    await waitFor(() => expect(callsOf(calls, "historySetSaved")[1]?.args).toEqual({ id: 12, saved: false }));
    expect(screen.getAllByRole("button", { name: "Unstar" })).toHaveLength(1);
  });

  it("play asks for the dictation's audio path", async () => {
    const { calls } = renderRoute("/");
    await screen.findByText(/cooper net ease cluster/);
    fireEvent.click(screen.getAllByRole("button", { name: "Play" })[0]);
    await waitFor(() => expect(callsOf(calls, "historyAudio")[0]?.args).toEqual({ id: 12 }));
    expect(await screen.findByLabelText("Dictation audio")).toBeInTheDocument();
  });

  it("re-transcribe shows a diff and Use this runs history_edit", async () => {
    const { calls } = renderRoute("/");
    await screen.findByText(/cooper net ease cluster/);
    fireEvent.click(screen.getAllByRole("button", { name: "Try again" })[0]);
    const pick = await screen.findByLabelText("Speech model for another try");
    expect((pick as HTMLSelectElement).options.length).toBeGreaterThan(0);
    fireEvent.click(screen.getByRole("button", { name: "Write it down" }));
    const diff = await screen.findByTestId("retranscribe-diff");
    expect(diff.querySelector("ins")?.textContent).toBe("Kubernetes");
    expect(diff.querySelector("del")?.textContent).toBe("cooper net ease");
    expect(callsOf(calls, "historyRetranscribe")[0].args).toMatchObject({ id: 12 });
    expect(callsOf(calls, "historyEdit")).toHaveLength(0);
    fireEvent.click(screen.getByRole("button", { name: /Use this/ }));
    await waitFor(() =>
      expect(callsOf(calls, "historyEdit")[0]?.args).toEqual({ id: 12, fin: "Can you deploy the Kubernetes cluster before the standup tomorrow?" }),
    );
    expect(await screen.findByText(/“Kubernetes”/)).toBeInTheDocument();
  });

  it("wordDiff marks replaced words", () => {
    expect(wordDiff("a b c", "a x c")).toEqual([
      { text: "a", kind: "same" },
      { text: "x", kind: "add" },
      { text: "b", kind: "del" },
      { text: "c", kind: "same" },
    ]);
    expect(wordDiff("", "hi there")).toEqual([{ text: "hi there", kind: "add" }]);
  });
});
