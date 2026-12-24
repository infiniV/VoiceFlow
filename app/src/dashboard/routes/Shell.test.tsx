import { describe, expect, it } from "vitest";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { events } from "@/lib/bindings";
import { callsOf, renderRoute } from "@/test/render";

const current = () => screen.getAllByRole("link").filter((a) => a.getAttribute("aria-current") === "page").map((a) => a.textContent);

describe("shell", () => {
  it("has four pages along the top", async () => {
    renderRoute("/");
    const links = within(await screen.findByRole("navigation", { name: "Main" })).getAllByRole("link");
    expect(links.map((a) => a.textContent)).toEqual(["Dictation", "Meetings", "Words", "Settings"]);
    expect(current()).toEqual(["Dictation"]);
  });

  it.each([
    ["/dictionary", "Words", "Words"],
    ["/models", "Settings", "Speech model"],
    ["/system", "Settings", "This computer"],
    ["/nowhere", "Dictation", "Dictation"],
  ])("%s still opens, under %s", async (path, page, heading) => {
    renderRoute(path);
    expect(await screen.findByRole("heading", { level: 1, name: heading })).toBeInTheDocument();
    expect(current()).toEqual([page]);
  });

  it("reaches the speech models and this computer from Settings", async () => {
    renderRoute("/settings");
    fireEvent.click(await screen.findByRole("link", { name: "Change the speech model" }));
    expect(await screen.findByRole("heading", { name: "Speech model" })).toBeInTheDocument();
    fireEvent.click(within(screen.getByRole("main")).getByRole("link", { name: "Settings" }));
    fireEvent.click(await screen.findByText("Rarely needed"));
    fireEvent.click(await screen.findByRole("link", { name: "Open This computer" }));
    expect(await screen.findByRole("heading", { name: "This computer" })).toBeInTheDocument();
  });

  it("reads the history again when a dictation ends", async () => {
    const { calls } = renderRoute("/");
    await screen.findByRole("article", { name: "Latest dictation" });
    const before = callsOf(calls, "historyList").length;
    await act(() => events.phaseEvent.emit("Idle"));
    await waitFor(() => expect(callsOf(calls, "historyList").length).toBe(before + 1));
  });

  it.each([true, false])("says what happened to the user's files, onboarded: %s", async (onboarded) => {
    renderRoute("/", { onboarded, notices: ["Your history file is damaged.", "Your settings were reset."] });
    expect(await screen.findByText("Your history file is damaged.")).toBeInTheDocument();
    expect(screen.getByText("Your settings were reset.")).toBeInTheDocument();
  });

  it("sends a fresh install to onboarding", async () => {
    renderRoute("/", { onboarded: false });
    expect(await screen.findByText("Hold a key. Speak. Release.")).toBeInTheDocument();
  });

  it("sends an onboarded install with no usable model to the model step", async () => {
    renderRoute("/", { modelReady: false });
    expect(await screen.findByText("Choose how VoiceFlow listens.")).toBeInTheDocument();
  });

  it("stays on Dictation when the selected model is ready", async () => {
    renderRoute("/");
    expect(await screen.findByRole("article", { name: "Latest dictation" })).toBeInTheDocument();
    expect(screen.queryByText("Choose how VoiceFlow listens.")).not.toBeInTheDocument();
  });
});
