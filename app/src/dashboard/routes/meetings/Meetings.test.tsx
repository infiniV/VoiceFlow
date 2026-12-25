import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { events } from "@/lib/bindings";
import type { MeetingEvent } from "@/lib/bindings";
import { callsOf, renderRoute } from "@/test/render";

const row = (name: string) => within(screen.getByText(name).closest("li")!);

describe("meetings list", () => {
  it("says what is news and nothing that is normal", async () => {
    renderRoute("/meetings");
    expect(await screen.findByText("Weekly sync: the new shop page")).toBeInTheDocument();
    expect(row("Weekly sync: the new shop page").getByText("31 min")).toBeInTheDocument();
    expect(row("Weekly sync: the new shop page").queryByText(/transcript|summary|done/i)).not.toBeInTheDocument();
    expect(row("Untitled meeting").getByText(/from VoiceFlow 1/)).toBeInTheDocument();
    expect(row("Untitled meeting").queryByText(/idle|not written/i)).not.toBeInTheDocument();
  });

  it("follows a transcript while it is written, and can stop it", async () => {
    const { calls } = renderRoute("/meetings");
    await screen.findByText("Design review");
    expect(row("Design review").getByText("Writing it down, 42%")).toBeInTheDocument();
    await act(() => events.jobEvent.emit({ id: 2, kind: "Transcribe", state: { Running: { progress: 0.8 } } }));
    expect(row("Design review").getByRole("progressbar")).toHaveAttribute("aria-valuenow", "80");
    fireEvent.click(row("Design review").getByRole("button", { name: "Stop writing down Design review" }));
    await waitFor(() => expect(callsOf(calls, "recordingCancelJob").at(-1)?.args).toEqual({ id: 2 }));
    await waitFor(() => expect(row("Design review").queryByRole("progressbar")).not.toBeInTheDocument());
  });

  it("says a transcript failed, that the recording is safe, and starts it again", async () => {
    const { calls } = renderRoute("/meetings");
    await screen.findByText("Design review");
    await act(() => events.jobEvent.emit({ id: 2, kind: "Transcribe", state: { Failed: { error: "not enough memory" } } }));
    expect(row("Design review").getByText("The transcript failed: not enough memory. The recording is safe.")).toBeInTheDocument();
    fireEvent.click(row("Design review").getByRole("button", { name: "Try Design review again" }));
    await waitFor(() => expect(callsOf(calls, "recordingTranscribe").at(-1)?.args).toEqual({ id: 2, model: null }));
  });

  it("says which recording was cut short by a full disk", async () => {
    renderRoute("/meetings", { meeting: "full" });
    expect(await screen.findByText("The disk got full, so the recording stopped early.")).toBeInTheDocument();
  });

  it("says what the page is for when it is empty", async () => {
    renderRoute("/meetings", { empty: true });
    expect(await screen.findByText("No meetings yet.")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Record a meeting" })).toBeInTheDocument();
  });
});

const tick = (e: Partial<MeetingEvent>) =>
  act(() => events.meetingEvent.emit({ id: 101, state: "Recording", elapsed_ms: 1000, level_l: 0.1, level_r: 0.1, call_quiet: false, ...e }));

describe("meeting recorder", () => {
  it("records the default devices, on two named sides", async () => {
    const { calls } = renderRoute("/meetings/record");
    expect(await screen.findByRole("option", { name: /PipeWire Sound Server/ })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Start recording" }));
    await waitFor(() => expect(callsOf(calls, "meetingStart")).toHaveLength(1));
    expect(callsOf(calls, "meetingStart")[0].args).toEqual({ mic: "alsa:pipewire", loopback: "pulse:monitor.speakers" });
    expect(await screen.findByRole("button", { name: "Stop and write it down" })).toBeInTheDocument();
    expect(screen.getByRole("meter", { name: "You, PipeWire Sound Server" })).toBeInTheDocument();
    expect(screen.getByRole("meter", { name: "Everyone else, from the computer" })).toBeInTheDocument();
    expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
  });

  it("uses the dictation microphone, unless an older version stored one for meetings", async () => {
    const first = renderRoute("/meetings/record", { settings: { audio: { input: "alsa:usb-yeti" } } });
    expect(await screen.findByLabelText("Microphone")).toHaveValue("alsa:usb-yeti");
    first.unmount();
    renderRoute("/meetings/record", { settings: { audio: { input: "alsa:usb-yeti" }, meetings: { mic: "alsa:pipewire" } } });
    expect(await screen.findByLabelText("Microphone")).toHaveValue("alsa:pipewire");
  });

  it("falls back to the default when the stored device is not plugged in", async () => {
    renderRoute("/meetings/record", { settings: { audio: { input: "alsa:gone" }, meetings: { loopback: "pulse:gone" } } });
    expect(await screen.findByLabelText("Microphone")).toHaveValue("alsa:pipewire");
    expect(screen.getByLabelText("Computer sound")).toHaveValue("pulse:monitor.speakers");
  });

  it("finds the recording again after leaving the page", async () => {
    renderRoute("/meetings/record");
    await screen.findByRole("button", { name: "Start recording" });
    await tick({ id: 7, elapsed_ms: 754_000 });
    expect(screen.getByRole("timer")).toHaveTextContent("0:12:34");
    expect(screen.getByRole("button", { name: "Stop and write it down" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Start recording" })).not.toBeInTheDocument();
  });

  it("says when the call has been silent for a minute, and takes it back", async () => {
    renderRoute("/meetings/record");
    await screen.findByRole("button", { name: "Start recording" });
    await tick({ elapsed_ms: 61_000, level_r: 0, call_quiet: true });
    expect(screen.getByRole("alert")).toHaveTextContent("No sound from the call for a minute. Is it playing through these speakers?");
    await tick({ elapsed_ms: 62_000 });
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it.each([
    ["OutOfSpace", "The disk is full. The recording stopped."],
    ["WriteFailed", "The recording can't be saved any more. It stopped."],
  ] as const)("says at once that the recording stopped: %s", async (state, says) => {
    renderRoute("/meetings/record");
    await screen.findByRole("button", { name: "Start recording" });
    await tick({ elapsed_ms: 750_000 });
    await tick({ state, elapsed_ms: 750_000, level_l: 0, level_r: 0 });
    const note = screen.getByRole("alert");
    expect(note).toHaveTextContent(says);
    expect(note).toHaveTextContent("The first 12:30 is kept.");
    expect(within(note).getByRole("link", { name: "Open what was kept" })).toHaveAttribute("href", "/meetings/101");
    expect(screen.queryByRole("button", { name: /Stop and/ })).not.toBeInTheDocument();
    expect(screen.getAllByText(says)).toHaveLength(1);
  });

  it("says it on another page too", async () => {
    renderRoute("/words");
    await screen.findByText("PipeWire");
    await tick({ state: "OutOfSpace", elapsed_ms: 750_000 });
    expect(await screen.findByRole("alert")).toHaveTextContent("The disk is full. The recording stopped. The first 12:30 is kept.");
    // The same news comes again when the row is saved, a moment longer or shorter.
    await tick({ state: "OutOfSpace", elapsed_ms: 749_900 });
    expect(screen.getAllByRole("alert")).toHaveLength(1);
    await tick({ state: "OutOfSpace", elapsed_ms: 0 });
    expect(screen.getAllByRole("alert").at(-1)).toHaveTextContent("Nothing was recorded.");
  });
});

describe("one meeting", () => {
  let play: ReturnType<typeof vi.fn>;
  beforeEach(() => {
    play = vi.fn(() => Promise.resolve());
    vi.spyOn(HTMLMediaElement.prototype, "play").mockImplementation(play as () => Promise<void>);
    vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(() => {});
  });

  it("has the light for a player: press, keys and a spoken position", async () => {
    renderRoute("/meetings/3");
    const at = await screen.findByRole("slider", { name: "Position in the recording" });
    expect(at).toHaveAttribute("aria-valuetext", "0:00 of 31:12");
    fireEvent.change(at, { target: { value: "120" } });
    expect(at).toHaveAttribute("aria-valuetext", "2:00 of 31:12");
    fireEvent.keyDown(at, { key: "ArrowRight" });
    expect(at).toHaveAttribute("aria-valuetext", "2:05 of 31:12");
    fireEvent.keyDown(at, { key: "ArrowLeft" });
    fireEvent.keyDown(at, { key: "ArrowLeft" });
    expect(at).toHaveAttribute("aria-valuetext", "1:55 of 31:12");
    expect(play).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Play" }));
    await waitFor(() => expect(play).toHaveBeenCalledTimes(1));
    fireEvent.click(await screen.findByRole("button", { name: "Pause" }));
    expect(at).toHaveAttribute("aria-valuetext", "1:55 of 31:12");
    expect(document.querySelector("audio")).toBeNull();
  });

  it("plays from a line of the transcript and marks it", async () => {
    renderRoute("/meetings/3");
    const said = await screen.findByText("Yes, if the last product photos are here by Monday.");
    const turn = said.closest("li")!;
    fireEvent.click(within(turn).getByRole("button", { name: /^Play from/ }));
    await waitFor(() => expect(play).toHaveBeenCalled());
    await waitFor(() => expect(turn).toHaveAttribute("aria-current", "true"));
  });

  it("shows the summary first and exports", async () => {
    const { calls } = renderRoute("/meetings/3");
    await screen.findByText("The new shop page goes live on the thirtieth.");
    expect(screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent)).toEqual(["In short", "What was said"]);
    fireEvent.change(screen.getByLabelText("Export format"), { target: { value: "Srt" } });
    fireEvent.click(screen.getByRole("button", { name: "Export" }));
    await waitFor(() => expect(callsOf(calls, "recordingExport")).toHaveLength(1));
    expect(callsOf(calls, "recordingExport")[0].args).toEqual({ id: 3, format: "Srt" });
    expect(await screen.findByText(/recording-3\.srt/)).toBeInTheDocument();
  });

  it("says next to Summarize that VoiceFlow stays offline", async () => {
    renderRoute("/meetings/3", { settings: { general: { offline: true }, text: { cleanup: { provider: "ollama" } } } });
    const button = await screen.findByRole("button", { name: "Summarize again" });
    expect(button).toBeDisabled();
    expect(button).toHaveAccessibleDescription(/“Stay offline” is on, so no summary can be written/);
  });

  it("offers a summary only when an AI service is set", async () => {
    const without = renderRoute("/meetings/3", { settings: { text: { cleanup: { provider: null } }, meetings: { summary_provider: null } } });
    await screen.findByText("What was said");
    expect(screen.queryByRole("button", { name: /Summarize/ })).not.toBeInTheDocument();
    without.unmount();
    renderRoute("/meetings/3", { settings: { text: { cleanup: { provider: "ollama" } }, meetings: { summary_provider: null } } });
    expect(await screen.findByRole("button", { name: "Summarize again" })).toBeInTheDocument();
  });

  it("keeps the notes when the title changes", async () => {
    const { calls } = renderRoute("/meetings/3", { notes: "Ask about Fedora." });
    const title = await screen.findByLabelText("Title");
    fireEvent.change(title, { target: { value: "Release train" } });
    fireEvent.blur(title);
    await waitFor(() => expect(callsOf(calls, "recordingUpdate")).toHaveLength(1));
    expect(callsOf(calls, "recordingUpdate")[0].args).toEqual({ id: 3, title: "Release train", notes: "Ask about Fedora." });
  });

  it("says why a recording is short", async () => {
    renderRoute("/meetings/4", { meeting: "full" });
    expect(await screen.findByText("The disk got full, so the recording stopped early.")).toBeInTheDocument();
  });

  it("starts a failed transcript again", async () => {
    const { calls } = renderRoute("/meetings/2");
    await screen.findByText("Writing it down, 42%");
    await act(() => events.jobEvent.emit({ id: 2, kind: "Transcribe", state: { Failed: { error: "VoiceFlow closed twice while writing it down" } } }));
    expect(screen.getByText("The transcript failed: VoiceFlow closed twice while writing it down. The recording is safe.")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(callsOf(calls, "recordingTranscribe")).toHaveLength(1));
  });
});
