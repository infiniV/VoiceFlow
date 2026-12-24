import { describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor } from "@testing-library/react";
import { callsOf, renderRoute } from "@/test/render";

describe("meetings list", () => {
  it("renders recordings from the backend", async () => {
    renderRoute("/meetings");
    expect(await screen.findByText("Weekly sync: release train")).toBeInTheDocument();
    expect(screen.getByText("Design review")).toBeInTheDocument();
    expect(screen.getByText("Untitled meeting")).toBeInTheDocument();
    expect(screen.getByText(/from VoiceFlow 1/)).toBeInTheDocument();
  });
});

describe("meeting recorder", () => {
  it("lists sources and starts with the default devices", async () => {
    const { calls } = renderRoute("/meetings/record");
    expect(await screen.findByRole("option", { name: /PipeWire Sound Server/ })).toBeInTheDocument();
    expect(screen.getByRole("option", { name: /Speakers \(monitor\)/ })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Start recording/ }));
    await waitFor(() => expect(callsOf(calls, "meetingStart")).toHaveLength(1));
    expect(callsOf(calls, "meetingStart")[0].args).toEqual({ mic: "alsa:pipewire", loopback: "pulse:monitor.speakers" });
    expect(await screen.findByRole("button", { name: /Stop and save/ })).toBeInTheDocument();
  });
});

describe("meeting detail", () => {
  it("renders transcript and summary, seeks on click, exports", async () => {
    const { calls } = renderRoute("/meetings/3");
    const seg = await screen.findByText("Yes, if release notes land by Monday.");
    expect(screen.getByText("Ship v2.0.0 on the 30th, Linux first.")).toBeInTheDocument();

    const player = screen.getByTestId("player") as HTMLAudioElement;
    let time = 0;
    Object.defineProperty(player, "currentTime", { configurable: true, get: () => time, set: (v: number) => (time = v) });
    Object.defineProperty(player, "play", { configurable: true, value: () => Promise.resolve() });
    fireEvent.click(seg);
    expect(time).toBeGreaterThan(0);
    expect(seg.closest("button")).toHaveAttribute("aria-current", "true");

    fireEvent.change(screen.getByLabelText("Export format"), { target: { value: "Srt" } });
    fireEvent.click(screen.getByRole("button", { name: /^Export$/ }));
    await waitFor(() => expect(callsOf(calls, "recordingExport")).toHaveLength(1));
    expect(callsOf(calls, "recordingExport")[0].args).toEqual({ id: 3, format: "Srt" });
    expect(await screen.findByText(/recording-3\.srt/)).toBeInTheDocument();
  });
});
