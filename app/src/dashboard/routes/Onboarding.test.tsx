import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { events } from "@/lib/bindings";
import type { CapabilityReport_Serialize, DictationRecord_Serialize, ModelStatus, Outcome } from "@/lib/bindings";
import { saveStep } from "@/dashboard/routes/onboarding/step";
import { desktopFixture, devicesFixture, historyFixture, pathsFixture, record } from "@/mock/fixtures";
import { callsOf, renderRoute } from "@/test/render";
import gnome from "../../../../crates/vf-platform/tests/golden/gnome.json";
import kde from "../../../../crates/vf-platform/tests/golden/kde.json";
import niri from "../../../../crates/vf-platform/tests/golden/niri.json";
import decodeRs from "../../../src-tauri/src/take/decode.rs?raw";

const MODEL = "cohere-2-nano-q8";
const SAID = "Look at the failing test and tell me why it fails.";
const pasted = { Pasted: { method: "VirtualKeyboard" as const } };
/** What a real desktop says: no desktop names the window that read the text. */
const sent = { Sent: { method: "VirtualKeyboard" as const } };
const notPasted = (reason: string, rest = false) => ({ NotPasted: { reason, press: "CtrlV" as const, rest } });
const notThere = { Failed: { error: `model ${MODEL} is not downloaded` } };

type Options = Parameters<typeof renderRoute>[1];
const open = (step: 0 | 1 | 2, opts: Options = {}) => {
  if (step) saveStep(pathsFixture().data_dir, step);
  return renderRoute("/", { onboarded: false, ...opts, override: { getCapabilities: () => desktopFixture("ready"), ...opts.override } });
};

const say = (fn: () => unknown) => act(async () => void (await fn()));
const press = (s = 1) => say(() => events.phaseEvent.emit({ Recording: { s, mode: "Hold", since_ms: 0 } }));
const release = (s = 1) => say(() => events.phaseEvent.emit({ Transcribing: { s } }));
const ended = (outcome: Outcome, id: number | null = 7) => say(() => events.takeEvent.emit({ id, outcome, notice: null }));
const model = (status: ModelStatus) => say(() => events.modelEvent.emit({ id: MODEL, status }));
const downloading = (mb: number, bps = 20_000_000): ModelStatus => ({ Downloading: { done: mb * 1e6, total: 527_797_280, bps } });

const box = () => screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Your words appear here" });
/** Step 3 is drawn and hears the app: a page listens a moment after it is drawn, and an event before that is lost. */
const tryIt = async () => {
  const found = await screen.findByRole("textbox", { name: "Your words appear here" });
  await say(() => {});
  // Asked for after the page asked, so answered after it too.
  await say(async () => (await events.takeEvent.listen(() => {}))());
  return found;
};
/** What a browser does with the paste keys. */
const paste = (text: string) =>
  act(async () => {
    fireEvent.paste(box(), { clipboardData: { getData: () => text } });
    fireEvent.change(box(), { target: { value: box().value + text } });
  });
const dictate = async (text = SAID, delivery: Parameters<typeof events.deliveredEvent.emit>[0]["delivery"] = pasted, s = 1) => {
  await press(s);
  await release(s);
  if ("Pasted" in delivery || "Sent" in delivery) await paste(text);
  await say(() => events.deliveredEvent.emit({ text, delivery }));
  await ended("Delivered");
};
const passed = () => screen.queryByRole("heading", { name: "That's all there is to it." });
const saved = (calls: Parameters<typeof callsOf>[0]) =>
  callsOf(calls, "setSettings").filter((c) => (c.args as { settings: { general: { onboarding_done: boolean } } }).settings.general.onboarding_done);

beforeEach(() => localStorage.clear());
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("setup, step 1", () => {
  it("says what it does, and starts the one download when asked", async () => {
    const { calls } = open(0, { modelReady: false });
    expect(await screen.findByRole("heading", { name: /Hold a key/ })).toBeInTheDocument();
    expect(await screen.findByText(/Downloads 528 MB once/)).toBeInTheDocument();
    expect(screen.getByText("1 of 3")).toBeInTheDocument();
    expect(callsOf(calls, "downloadModel")).toHaveLength(0);
    fireEvent.click(screen.getByRole("button", { name: "Set it up" }));
    expect(await screen.findByRole("heading", { name: "Say something." })).toBeInTheDocument();
    await waitFor(() => expect(callsOf(calls, "downloadModel").map((c) => c.args)).toEqual([{ id: MODEL }]));
    await model(downloading(148));
    expect(screen.getByText(/148 of 528 MB/)).toBeInTheDocument();
    expect(screen.getByRole("progressbar", { name: "Speech model download" })).toHaveAttribute("aria-valuenow", "28");
  });

  it("downloads nothing when the speech model is already here", async () => {
    const { calls } = open(0);
    expect(await screen.findByText(/already on this computer/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Set it up" }));
    await screen.findByRole("heading", { name: "Say something." });
    expect(callsOf(calls, "downloadModel")).toHaveLength(0);
    expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();
  });
});

describe("setup on a Mac", () => {
  it.each(["MacOs", "Windows", "Linux"] as const)("says experimental on macOS only (%s)", async (os) => {
    const report = desktopFixture("ready");
    open(0, { override: { getCapabilities: () => ({ ...report, caps: { ...report.caps, os } }) } });
    await screen.findByText(/already on this computer/);
    await say(() => {});
    expect(screen.queryAllByText(/VoiceFlow on macOS is experimental/)).toHaveLength(os === "MacOs" ? 1 : 0);
  });
});

describe("setup, the older VoiceFlow", () => {
  it("copies its history only when asked, and says how much", async () => {
    const { calls } = open(0, { v1: true });
    const copy = await screen.findByRole("button", { name: "Copy them here" });
    expect(callsOf(calls, "importV1")).toHaveLength(0);
    fireEvent.click(copy);
    expect(await screen.findByText("Copied 214 dictations and 1 meeting.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Copy them here" })).not.toBeInTheDocument();
  });

  it("says why nothing was copied, and can try again", async () => {
    open(0, { v1: true, override: { importV1: () => { throw { code: "internal", message: "the disk is full" }; } } });
    fireEvent.click(await screen.findByRole("button", { name: "Copy them here" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Nothing was copied: the disk is full");
    expect(screen.getByRole("button", { name: "Copy them here" })).toBeEnabled();
  });

  it("is not mentioned when there is none", async () => {
    open(0);
    await screen.findByText(/already on this computer/);
    expect(screen.queryByText(/older VoiceFlow/)).not.toBeInTheDocument();
  });
});

describe("setup, the download", () => {
  it("says that VoiceFlow stays offline, and downloads once that is turned off", async () => {
    const { calls } = open(1, { modelReady: false, settings: { general: { offline: true } } });
    expect(await screen.findByRole("alert")).toHaveTextContent("“Stay offline” is on, so the speech model can't be downloaded.");
    fireEvent.click(screen.getByRole("button", { name: "Turn it off and download" }));
    await waitFor(() => expect(callsOf(calls, "downloadModel")).toHaveLength(2));
    expect(callsOf(calls, "setSettings")[0].args).toMatchObject({ settings: { general: { offline: false } } });
    expect(await screen.findByText(/Getting the speech model/)).toBeInTheDocument();
  });

  it("says where it stopped, carries on from there, and never blocks the other steps", async () => {
    const { calls } = open(1, { modelReady: false });
    // Closing the window did not take back the yes, so it starts again by itself.
    await waitFor(() => expect(callsOf(calls, "downloadModel")).toHaveLength(1));
    await model(downloading(212));
    await model({ Failed: { error: "https://example.test: error sending request" } });
    expect(await screen.findByRole("alert")).toHaveTextContent("The download stopped at 212 of 528 MB. Check your connection.");
    expect(screen.getByText(/Your voice/i)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Skip for now" }));
    await tryIt();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(callsOf(calls, "downloadModel")).toHaveLength(2));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(screen.getByText(/212 of 528 MB/)).toBeInTheDocument();
    await model("Ready");
    expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();
  });

  it.each([
    ["No space left on device (os error 28)", /no room/i],
    ["checksum mismatch for x: got a, want b", /arrived damaged/],
  ])("names the cause: %s", async (error, words) => {
    open(1, { modelReady: false });
    await screen.findByRole("progressbar");
    await model({ Failed: { error } });
    expect(await screen.findByRole("alert")).toHaveTextContent(words);
  });

  it("says when it is slow, and when it stands still", async () => {
    open(1, { modelReady: false });
    await screen.findByRole("progressbar");
    await model(downloading(100, 300_000));
    expect(screen.getByText(/slow connection.*24 min left/i)).toBeInTheDocument();
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    await model(downloading(101));
    act(() => void vi.advanceTimersByTime(10_000));
    expect(screen.getByText(/stands still at 101 of 528 MB/)).toBeInTheDocument();
  });
});

describe("setup, step 2", () => {
  const speak = () => say(() => events.levelEvent.emit({ rms: 0.2 }));

  it("goes on once it hears the user", async () => {
    const { calls } = open(1);
    const next = await screen.findByRole("button", { name: "That's me" });
    await waitFor(() => expect(callsOf(calls, "micTest")[0]?.args).toEqual({ on: true }));
    expect(next).toBeDisabled();
    await speak();
    expect(next).toBeEnabled();
    fireEvent.click(next);
    await tryIt();
    await waitFor(() => expect(callsOf(calls, "micTest").at(-1)?.args).toEqual({ on: false }));
  });

  it("does not point at a moving light when motion is off", async () => {
    vi.stubGlobal("matchMedia", (query: string) => ({ matches: query.includes("reduced-motion"), addEventListener: () => {}, removeEventListener: () => {} }));
    open(1);
    expect(await screen.findByText("The button lights up when VoiceFlow hears you.")).toBeInTheDocument();
    expect(screen.queryByText(/What you see below/)).not.toBeInTheDocument();
  });

  it("names a silent microphone, and starts over with another one", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"], shouldAdvanceTime: true });
    const { calls } = open(1);
    await screen.findByRole("button", { name: "That's me" });
    await waitFor(() => expect(screen.getByRole("combobox", { name: "Microphone" })).toHaveTextContent("Blue Yeti"));
    act(() => void vi.advanceTimersByTime(6_000));
    expect(await screen.findByText(/Nothing yet from PipeWire Sound Server\. Try another one, or check that it isn't muted\./)).toBeInTheDocument();
    fireEvent.change(screen.getByRole("combobox", { name: "Microphone" }), { target: { value: "alsa:usb-yeti" } });
    await waitFor(() => expect(callsOf(calls, "setSettings")[0]?.args).toMatchObject({ settings: { audio: { input: "alsa:usb-yeti" } } }));
    await waitFor(() => expect(screen.queryByText(/Nothing yet from/)).not.toBeInTheDocument());
  });

  it("says when there is no microphone, and looks again", async () => {
    let there = false;
    open(1, {
      override: {
        listDevices: () => (there ? devicesFixture().slice(0, 2) : []),
        micTest: () => {
          if (!there) throw { code: "no_mic", message: "no microphone is open" };
          return null;
        },
      },
    });
    expect(await screen.findByText(/No microphone found/)).toBeInTheDocument();
    there = true;
    fireEvent.click(screen.getByRole("button", { name: "Look again" }));
    expect(await screen.findByRole("button", { name: "That's me" })).toBeInTheDocument();
    expect(screen.queryByText(/No microphone found/)).not.toBeInTheDocument();
  });
});

describe("setup, step 3 passes only on the user's own voice", () => {
  it("passes when a dictation lands in the box, and is finished from then on", async () => {
    const { calls } = open(2);
    await tryIt();
    expect(box()).toHaveFocus();
    await dictate();
    expect(passed()).toBeInTheDocument();
    expect(box()).toHaveValue(SAID);
    expect(screen.getByText(/tap it again to finish/)).toBeInTheDocument();
    await waitFor(() => expect(saved(calls)).toHaveLength(1));
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    expect(await screen.findByRole("article", { name: "Latest dictation" })).toBeInTheDocument();
  });

  it("does not pass on typed text, pasted text or an old transcript", async () => {
    const { calls } = open(2, { history: historyFixture() });
    await tryIt();
    fireEvent.change(box(), { target: { value: SAID } });
    await paste(SAID);
    // The end of a take nobody spoke on this page: a recovered one, or "paste the last one again".
    await say(() => events.deliveredEvent.emit({ text: SAID, delivery: pasted }));
    await ended("Delivered", 12);
    await ended({ Kept: { why: "Restart" } }, 11);
    await say(() => events.phaseEvent.emit("Idle"));
    expect(passed()).not.toBeInTheDocument();
    expect(saved(calls)).toHaveLength(0);
  });

  it("does not pass on a paste from before the dictation, or on another text", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"], shouldAdvanceTime: true });
    open(2);
    await tryIt();
    await paste(SAID);
    await press();
    await release();
    await paste("Something else.");
    await say(() => events.deliveredEvent.emit({ text: SAID, delivery: pasted }));
    await ended("Delivered");
    act(() => void vi.advanceTimersByTime(3_000));
    expect(await screen.findByText(/landed somewhere else/)).toBeInTheDocument();
    expect(passed()).not.toBeInTheDocument();
  });

  it("passes on a sent text only when it is in the box", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"], shouldAdvanceTime: true });
    open(2);
    await tryIt();
    await press();
    await release();
    await say(() => events.deliveredEvent.emit({ text: SAID, delivery: sent }));
    await ended("Delivered");
    act(() => void vi.advanceTimersByTime(3_000));
    expect(await screen.findByText(/landed somewhere else/)).toBeInTheDocument();
    expect(passed()).not.toBeInTheDocument();
    await dictate(SAID, sent, 2);
    expect(passed()).toBeInTheDocument();
    expect(screen.queryByText(/not pasted/)).not.toBeInTheDocument();
  });

  it("says why a text was copied and not pasted, until one is pasted", async () => {
    open(2);
    await tryIt();
    await dictate(SAID, notPasted("You had moved to another window."));
    expect(passed()).toBeInTheDocument();
    expect(box()).toHaveValue(SAID);
    expect(screen.getByText(/That one was copied, not pasted\. You had moved to another window\. Dictate once more/)).toBeInTheDocument();
    await dictate("Now it works.", sent, 2);
    expect(screen.queryByText(/not pasted/)).not.toBeInTheDocument();
  });

  it("says when only the first part was pasted, and shows all of it", async () => {
    open(2);
    await tryIt();
    await press();
    await release();
    await paste("Look at the failing test ");
    await say(() => events.deliveredEvent.emit({ text: SAID, delivery: notPasted("The window did not take it.", true) }));
    await ended("Delivered");
    expect(passed()).toBeInTheDocument();
    expect(box()).toHaveValue(SAID);
    expect(screen.getByText(/Only the first part was pasted\. The window did not take it\./)).toBeInTheDocument();
  });

  it("does not pass on the key alone", async () => {
    open(2);
    await tryIt();
    await press();
    expect(screen.getByText(/Listening/)).toBeInTheDocument();
    await ended("Cancelled");
    expect(passed()).not.toBeInTheDocument();
    await press(2);
    await release(2);
    await ended({ Empty: { why: "DeadMic" } });
    expect(screen.getByText(/The microphone was silent/)).toBeInTheDocument();
    expect(passed()).not.toBeInTheDocument();
  });

  it("offers to ask the desktop before the first dictation", async () => {
    const { calls } = open(2, { override: { getCapabilities: () => desktopFixture("asks") } });
    await tryIt();
    expect(await screen.findByText(/GNOME has to agree once/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Allow pasting" }));
    await waitFor(() => expect(callsOf(calls, "allowPaste")).toHaveLength(1));
    expect(await screen.findByText(/VoiceFlow can paste now/)).toBeInTheDocument();
  });

  it("shows the words and says so when this desktop can only copy", async () => {
    open(2, { override: { getCapabilities: () => desktopFixture("copy") } });
    await tryIt();
    expect(await screen.findByText(/can't press the paste keys here/)).toBeInTheDocument();
    expect(screen.getByText("sudo udevadm control --reload")).toBeInTheDocument();
    await dictate(SAID, notPasted("VoiceFlow could not press the paste keys."));
    expect(passed()).toBeInTheDocument();
    expect(box()).toHaveValue(SAID);
    expect(screen.getByText(/can't press the paste keys here/)).toBeInTheDocument();
    expect(screen.getByText("sudo udevadm control --reload")).toBeInTheDocument();
  });

  it("keeps a dictation made during the download, and writes it when the model is here", async () => {
    let row: DictationRecord_Serialize = record(7, 0, "", { outcome: notThere });
    const { calls } = open(2, { modelReady: false, override: { historyList: () => ({ items: [row], total: 1 }) } });
    await tryIt();
    // The row is there from an earlier window. Only its text passes.
    expect(await screen.findByText(/It's kept/)).toBeInTheDocument();
    await press();
    await release();
    await ended(notThere, 7);
    expect(screen.getByText(/It's kept/)).toBeInTheDocument();
    expect(passed()).not.toBeInTheDocument();
    await model("Ready");
    row = record(7, 0, SAID, { outcome: { Kept: { why: "Retry" } } });
    await ended({ Kept: { why: "Retry" } }, 7);
    expect(await screen.findByRole("heading", { name: "That's all there is to it." })).toBeInTheDocument();
    expect(box()).toHaveValue(SAID);
    expect(screen.getByText(/waited for the speech model, so it wasn't pasted/)).toBeInTheDocument();
    await waitFor(() => expect(saved(calls)).toHaveLength(1));
    await dictate("Once more.", pasted, 2);
    expect(screen.queryByText(/wasn't pasted/)).not.toBeInTheDocument();
  });

  it("knows a missing model by the words the app uses for it", () => {
    expect(decodeRs).toContain('"model {} is not downloaded"');
  });

  it("can be skipped, and then says what nobody has checked", async () => {
    const { calls } = open(2);
    await tryIt();
    expect(screen.getByText(/Skipping leaves/)).toHaveTextContent(/key.*speech model.*pasting.*unchecked/);
    fireEvent.click(screen.getByRole("button", { name: "Skip" }));
    expect(await screen.findByRole("heading", { name: "Not tried yet." })).toBeInTheDocument();
    expect(screen.getAllByRole("listitem").map((l) => l.textContent)).toEqual([expect.stringMatching(/key/), expect.stringMatching(/microphone/), expect.stringMatching(/speech model/), expect.stringMatching(/pasting/i)]);
    expect(saved(calls)).toHaveLength(0);
    fireEvent.click(screen.getByRole("button", { name: "Go back and try" }));
    await tryIt();
    fireEvent.click(screen.getByRole("button", { name: "Skip" }));
    fireEvent.click(await screen.findByRole("button", { name: "Open VoiceFlow" }));
    await waitFor(() => expect(saved(calls)).toHaveLength(1));
    expect(await screen.findByRole("navigation", { name: "Main" })).toBeInTheDocument();
  });
});

describe("setup, the key", () => {
  it.each([["GNOME", gnome], ["KDE", kde]])("%s can't be asked for Ctrl+Super: that comes first, with a key that works", async (name, golden) => {
    let report = golden as CapabilityReport_Serialize;
    const { calls } = open(2, { override: { getCapabilities: () => report } });
    expect(await screen.findByRole("heading", { name: "First, pick another key." })).toBeInTheDocument();
    expect(screen.getByText(`VoiceFlow can't ask ${name} for Ctrl+Super. Pick a key like F9 instead.`)).toBeInTheDocument();
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    report = desktopFixture("ready");
    fireEvent.click(screen.getByRole("button", { name: "Use F9" }));
    expect(await screen.findByRole("heading", { name: "Hold F9 and say a sentence." })).toBeInTheDocument();
    expect(callsOf(calls, "setSettings").at(-1)?.args).toMatchObject({ settings: { hotkeys: { hold: [{ F: 9 }] } } });
    expect(await tryIt()).toBeInTheDocument();
  });

  it("niri can't use Ctrl+Super either, and F9 needs a line there", async () => {
    let report = niri as CapabilityReport_Serialize;
    open(2, { override: { getCapabilities: () => report } });
    expect(await screen.findByRole("heading", { name: "First, pick another key." })).toBeInTheDocument();
    expect(screen.getByText("niri can't use Ctrl+Super. Pick a key like F9 instead.")).toBeInTheDocument();
    expect(screen.getByText(/^F9 works here, with one line in your desktop's settings file\./)).toBeInTheDocument();
    report = desktopFixture("lines");
    fireEvent.click(screen.getByRole("button", { name: "Use F9" }));
    expect(await screen.findByTestId("snippet")).toBeInTheDocument();
  });

  it("shows the lines this desktop needs, and goes on when the key is heard", async () => {
    open(2, { override: { getCapabilities: () => desktopFixture("lines") } });
    expect(await screen.findByTestId("snippet")).toHaveTextContent("release = true");
    expect(screen.getByRole("button", { name: /^Copy: / })).toBeInTheDocument();
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    await press();
    expect(screen.queryByTestId("snippet")).not.toBeInTheDocument();
    expect(box()).toHaveFocus();
    await release();
    await paste(SAID);
    await say(() => events.deliveredEvent.emit({ text: SAID, delivery: pasted }));
    expect(passed()).toBeInTheDocument();
  });

  it("takes another key, and refuses one that is in use", async () => {
    const { calls } = open(2);
    await tryIt();
    const pick = (keys: { key: string; code: string }[]) => {
      fireEvent.click(screen.getByRole("button", { name: /Use another key/ }));
      for (const k of keys) fireEvent.keyDown(window, k);
      fireEvent.keyUp(window, keys.at(-1)!);
    };
    pick([{ key: "Control", code: "ControlLeft" }, { key: "Alt", code: "AltLeft" }, { key: "f", code: "KeyF" }]);
    expect(await screen.findByText(/already the key for/)).toBeInTheDocument();
    pick([{ key: "F9", code: "F9" }]);
    await waitFor(() => expect(callsOf(calls, "setSettings").at(-1)?.args).toMatchObject({ settings: { hotkeys: { hold: [{ F: 9 }] } } }));
    expect(await screen.findByRole("heading", { name: "Hold F9 and say a sentence." })).toBeInTheDocument();
  });

  it("says what to do when nothing happens", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"], shouldAdvanceTime: true });
    open(2);
    await tryIt();
    act(() => void vi.advanceTimersByTime(20_000));
    expect(await screen.findByText(/Nothing happens when you press it\?/)).toBeInTheDocument();
  });
});

describe("setup, around it", () => {
  it("opens at the step where the window was closed", async () => {
    const first = open(0);
    fireEvent.click(await screen.findByRole("button", { name: "Set it up" }));
    fireEvent.click(await screen.findByRole("button", { name: "Skip for now" }));
    await tryIt();
    first.unmount();
    renderRoute("/", { onboarded: false, override: { getCapabilities: () => desktopFixture("ready") } });
    expect(await tryIt()).toBeInTheDocument();
    expect(screen.getByText("3 of 3")).toBeInTheDocument();
  });

  it("does not take the step from another data folder", async () => {
    saveStep("/somewhere/else", 2);
    renderRoute("/", { onboarded: false });
    expect(await screen.findByText("1 of 3")).toBeInTheDocument();
  });

  it("starts again from Settings without changing a setting, and can be left", async () => {
    const { calls } = renderRoute("/onboarding", { onboarded: true, override: { getCapabilities: () => desktopFixture("ready") } });
    fireEvent.click(await screen.findByRole("button", { name: "Set it up" }));
    fireEvent.click(await screen.findByRole("button", { name: "Skip for now" }));
    await tryIt();
    fireEvent.click(screen.getByRole("link", { name: "Leave setup" }));
    expect(await screen.findByRole("searchbox", { name: "Find a setting" })).toBeInTheDocument();
    expect(callsOf(calls, "setSettings")).toHaveLength(0);
    expect(callsOf(calls, "selectModel")).toHaveLength(0);
  });

  it("cannot be left on a first run", async () => {
    open(0);
    await screen.findByRole("button", { name: "Set it up" });
    expect(screen.queryByRole("link", { name: "Leave setup" })).not.toBeInTheDocument();
  });

  it("works by keyboard from the first step to the last", async () => {
    const user = userEvent.setup();
    open(0);
    const main = await screen.findByRole("button", { name: "Set it up" });
    await waitFor(() => expect(main).toHaveFocus());
    await user.keyboard("{Enter}");
    const skip = await screen.findByRole("button", { name: "Skip for now" });
    while (document.activeElement !== skip) await user.tab();
    await user.keyboard("{Enter}");
    await waitFor(async () => expect(await tryIt()).toHaveFocus());
    await dictate();
    const done = screen.getByRole("button", { name: "Done" });
    for (let i = 0; i < 4 && document.activeElement !== done; i++) await user.tab();
    expect(done).toHaveFocus();
    await user.keyboard("{Enter}");
    expect(await screen.findByRole("navigation", { name: "Main" })).toBeInTheDocument();
  });

  it("speaks plainly, and leaves meetings and AI for later", async () => {
    const { container } = open(0, { modelReady: false });
    const read = () => container.querySelector(".ob")!.textContent;
    fireEvent.click(await screen.findByRole("button", { name: "Set it up" }));
    let all = read();
    fireEvent.click(await screen.findByRole("button", { name: "Skip for now" }));
    await tryIt();
    all += read();
    fireEvent.click(screen.getByRole("button", { name: "Skip" }));
    all += read();
    expect(all).not.toMatch(/meeting|\bAI\b|rewrit|transcri|provider|overlay|hotkey|chord|inject|!|—/i);
  });
});

