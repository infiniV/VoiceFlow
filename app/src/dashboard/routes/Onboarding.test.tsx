import { describe, expect, it } from "vitest";
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { events } from "@/lib/bindings";
import { callsOf, renderRoute } from "@/test/render";

describe("Onboarding", () => {
  it("renders Welcome", async () => {
    renderRoute("/onboarding", { onboarded: false });
    expect(await screen.findByText("Hold a key. Speak. Release.")).toBeInTheDocument();
    expect(screen.getByText(/Everything stays on this machine/)).toBeInTheDocument();
  });

  it("starts the mic test on the Mic step", async () => {
    const { calls } = renderRoute("/onboarding", { onboarded: false });
    fireEvent.click(await screen.findByRole("button", { name: "Set it up" }));
    expect(await screen.findByText("Say something.")).toBeInTheDocument();
    await waitFor(() => expect(callsOf(calls, "micTest")[0]?.args).toEqual({ on: true }));
  });

  it("downloads and selects the model in the background and keeps Continue enabled", async () => {
    const { calls } = renderRoute("/onboarding?step=2", { onboarded: false });
    expect(await screen.findByText(/^Recommended, /)).toBeInTheDocument();
    fireEvent.click(screen.getByText("Cohere Transcribe 2 Nano (small)"));
    fireEvent.click(screen.getByRole("button", { name: /Download/ }));
    await waitFor(() => expect(callsOf(calls, "downloadModel")[0]?.args).toEqual({ id: "cohere-2-nano-q4" }));
    await waitFor(() => expect(callsOf(calls, "selectModel")[0]?.args).toEqual({ id: "cohere-2-nano-q4" }));
    expect(screen.getByRole("button", { name: /Continue/ })).toBeEnabled();
  });

  it("marks onboarding done from the Done step", async () => {
    const { calls } = renderRoute("/onboarding?step=4", { onboarded: false });
    fireEvent.click(await screen.findByRole("button", { name: /Open VoiceFlow/ }));
    await waitFor(() => expect(callsOf(calls, "setSettings")[0]?.args).toMatchObject({ settings: { general: { onboarding_done: true } } }));
  });

  describe("hotkey test", () => {
    it("does not pass on a keypress inside the window", async () => {
      renderRoute("/onboarding?step=3", { onboarded: false });
      expect(await screen.findByText(/Waiting for Ctrl\+Super/)).toBeInTheDocument();
      fireEvent.keyDown(window, { key: "Meta", ctrlKey: true, metaKey: true });
      fireEvent.keyDown(window, { key: "Control", ctrlKey: true, metaKey: true });
      expect(screen.queryByText(/heard your key/)).not.toBeInTheDocument();
      expect(screen.getByText(/Waiting for Ctrl\+Super/)).toBeInTheDocument();
    });

    it("passes when the global hotkey starts a recording, and cancels that recording", async () => {
      const { calls } = renderRoute("/onboarding?step=3", { onboarded: false });
      await screen.findByText(/Waiting for Ctrl\+Super/);
      await act(async () => {
        await events.phaseEvent.emit({ Recording: { s: 1, mode: "Hold", since_ms: 0 } });
      });
      expect(await screen.findByText("VoiceFlow heard your key.")).toBeInTheDocument();
      await waitFor(() => expect(callsOf(calls, "dictationCancel")).toHaveLength(1));
    });

    it("shows the compositor bind with a Copy button and advises against a modifier-only hold on Hyprland", async () => {
      renderRoute("/onboarding?step=3", { onboarded: false });
      const pre = await screen.findByTestId("snippet");
      expect(pre).toHaveTextContent('hl.dsp.global("io.github.infiniv.VoiceFlow:hold")');
      expect(pre).toHaveTextContent("release = true");
      expect(screen.getByRole("button", { name: /^Copy: / })).toBeInTheDocument();
      expect(screen.getByTestId("chord-advice")).toHaveTextContent(/Ctrl\+Space/);
    });

    it("captures a different chord and saves it", async () => {
      const { calls } = renderRoute("/onboarding?step=3", { onboarded: false });
      fireEvent.click(await screen.findByRole("button", { name: /^Dictation key/ }));
      fireEvent.keyDown(window, { key: "Control", code: "ControlLeft" });
      fireEvent.keyDown(window, { key: " ", code: "Space" });
      fireEvent.keyUp(window, { key: " ", code: "Space" });
      await waitFor(() =>
        expect(callsOf(calls, "setSettings").at(-1)?.args).toMatchObject({ settings: { hotkeys: { hold: ["Ctrl", { Named: "Space" }] } } }),
      );
      await waitFor(() => expect(screen.queryByTestId("chord-advice")).not.toBeInTheDocument());
    });
  });
});
