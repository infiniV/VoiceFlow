import { describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor } from "@testing-library/react";
import { callsOf, renderRoute } from "@/test/render";

describe("Onboarding", () => {
  it("renders Welcome", async () => {
    renderRoute("/onboarding", { onboarded: false });
    expect(await screen.findByText("Hold a key. Speak. Release.")).toBeInTheDocument();
    expect(screen.getByText("Everything stays on this machine")).toBeInTheDocument();
  });

  it("starts the mic test on the Mic step", async () => {
    const { calls } = renderRoute("/onboarding", { onboarded: false });
    fireEvent.click(await screen.findByRole("button", { name: /Set up VoiceFlow/ }));
    expect(await screen.findByText("Say something.")).toBeInTheDocument();
    await waitFor(() => expect(callsOf(calls, "micTest")[0]?.args).toEqual({ on: true }));
  });

  it("downloads and selects the model in the background and keeps Continue enabled", async () => {
    const { calls } = renderRoute("/onboarding?step=2", { onboarded: false });
    expect(await screen.findByText("Recommended")).toBeInTheDocument();
    fireEvent.click(screen.getByText("Whisper Base (English)"));
    fireEvent.click(screen.getByRole("button", { name: /Download/ }));
    await waitFor(() => expect(callsOf(calls, "downloadModel")[0]?.args).toEqual({ id: "whisper-base-en" }));
    await waitFor(() => expect(callsOf(calls, "selectModel")[0]?.args).toEqual({ id: "whisper-base-en" }));
    expect(screen.getByRole("button", { name: /Continue/ })).toBeEnabled();
  });

  it("marks onboarding done from the Done step", async () => {
    const { calls } = renderRoute("/onboarding?step=4", { onboarded: false });
    fireEvent.click(await screen.findByRole("button", { name: /Open VoiceFlow/ }));
    await waitFor(() => expect(callsOf(calls, "setSettings")[0]?.args).toMatchObject({ settings: { general: { onboarding_done: true } } }));
  });
});
