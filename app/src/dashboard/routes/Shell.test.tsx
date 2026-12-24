import { describe, expect, it } from "vitest";
import { screen } from "@testing-library/react";
import { renderRoute } from "@/test/render";

describe("shell", () => {
  it("renders nav and the hold chord from settings", async () => {
    renderRoute("/");
    expect(await screen.findByText("Ctrl+Super")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /System check/ })).toBeInTheDocument();
  });

  it("sends a fresh install to onboarding", async () => {
    renderRoute("/", { onboarded: false });
    expect(await screen.findByText("Hold a key. Speak. Release.")).toBeInTheDocument();
  });

  it("sends an onboarded install with no usable model to the model step", async () => {
    renderRoute("/", { modelReady: false });
    expect(await screen.findByText("Choose how VoiceFlow listens.")).toBeInTheDocument();
  });

  it("stays on Home when the selected model is ready", async () => {
    renderRoute("/");
    expect(await screen.findByText("Ctrl+Super")).toBeInTheDocument();
    expect(screen.queryByText("Choose how VoiceFlow listens.")).not.toBeInTheDocument();
  });
});
