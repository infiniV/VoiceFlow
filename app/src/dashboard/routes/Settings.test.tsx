import { describe, expect, it } from "vitest";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { events } from "@/lib/bindings";
import type { Settings_Deserialize, Settings_Serialize, UpdateState } from "@/lib/bindings";
import { callsOf, renderRoute } from "@/test/render";
import { deepMerge } from "@/lib/merge";
import { desktopFixture, settingsFixture, updatesFixture } from "@/mock/fixtures";
import { fields, matches, rows } from "@/dashboard/routes/settingsFields";
import type { RowId } from "@/dashboard/routes/settingsFields";
import { keyFromEvent, normalizeChord } from "@/dashboard/components/ChordInput";
import { pickModel } from "@/dashboard/routes/settings/pickModel";

function leafPaths(obj: Record<string, unknown>, prefix = ""): string[] {
  return Object.entries(obj).flatMap(([k, v]) => {
    const path = prefix ? `${prefix}.${k}` : k;
    if (fields.some((f) => f.path === path)) return [path];
    if (v !== null && typeof v === "object" && !Array.isArray(v)) return leafPaths(v as Record<string, unknown>, path);
    return [path];
  });
}

/** The page once its settings are there, with a way to ask for one row. */
async function open(over: Settings_Deserialize = {}, opts: Parameters<typeof renderRoute>[1] = {}) {
  let stored = deepMerge(settingsFixture(), over);
  const view = renderRoute("/settings", {
    ...opts,
    override: {
      getSettings: () => stored,
      setSettings: ({ settings }) => (stored = deepMerge(stored, settings)),
      ...opts.override,
    },
  });
  const search = await screen.findByRole("searchbox", { name: "Find a setting" });
  const find = (id: RowId) => view.container.querySelector<HTMLElement>(`[data-row="${id}"]`);
  const row = (id: RowId) => within(find(id)!);
  const visible = () => [...view.container.querySelectorAll<HTMLElement>("[data-row]")].filter((r) => !r.closest("[hidden]") && !r.closest("details:not([open])")).map((r) => r.dataset.row);
  const saved = () => callsOf(view.calls, "setSettings").map((c) => (c.args as { settings: Settings_Serialize }).settings);
  return { ...view, search, find, row, visible, saved, stored: () => stored };
}

const press = (...keys: { key: string; code: string }[]) => {
  for (const k of keys) fireEvent.keyDown(window, k);
  fireEvent.keyUp(window, keys[0]);
};
const F8 = { key: "F8", code: "F8" };

/** Every field away from its default, as an old version could have stored it. */
const OLD: Settings_Deserialize = {
  general: { onboarding_done: true, launch_at_login: true, learning: false, offline: true, updates: false },
  hotkeys: { hold: ["Alt", { Named: "Space" }], toggle: ["Ctrl", "Shift", { F: 9 }], fix_last: ["Super", { Char: "f" }], paste_last: ["Super", { Char: "v" }], language_hold: ["Ctrl", "Alt"], method: { Force: "Portal" } },
  audio: { input: "alsa:usb-yeti", cues: false },
  stt: { model: "parakeet-v3-q8", language: { Code: "de" }, compute: "Gpu", alt_language: { Code: "fr" }, unload_after: "Hour1" },
  text: { fillers: false, spoken_punctuation: true, scratch_that: true, file_names: false, cleanup: { enabled: true, provider: "openai", model: "llama", style: "Code", instruction: "Rewrite as an email" } },
  output: { mode: "ClipboardOnly", chord: "CtrlShiftV", restore_clipboard: false, prepend_space: true, append_space: true, per_app: [{ app: "foot", chord: "ShiftInsert", cleanup: false, style: "Casual" }] },
  ui: { theme: "Dark", overlay: false, overlay_position: "Top", live_words: false, reduced_motion: true },
  history: { retention: "Days30", keep_audio: false },
  meetings: { mic: "mic", loopback: "monitor", auto_transcribe: false, auto_summarize: true, auto_title: false, summary_provider: "anthropic", summary_model: "claude", summary_prompt: "Bullet points" },
};

describe("the table of fields", () => {
  it("accounts for every field exactly once", () => {
    const paths = fields.map((f) => f.path);
    expect(new Set(paths).size).toBe(paths.length);
    const leaves = leafPaths(settingsFixture()).filter((p) => p !== "version");
    expect(fields.filter((f) => f.as !== "removed").map((f) => f.path).sort()).toEqual(leaves.sort());
  });

  it("lists what was removed, and none of it is still stored", () => {
    const removed = fields.filter((f) => f.as === "removed").map((f) => f.path);
    expect(removed).toEqual(["hotkeys.command", "audio.pause_media", "stt.incremental", "text.cleanup.prompts", "text.cleanup.prompt"]);
  });

  it("finds a shown field by its old name", () => {
    for (const f of fields) if (f.as === "shown") expect(matches(f.row, f.was), f.path).toBe(true);
  });
});

describe("the page", () => {
  it("shows 16 rows, and the rest under Rarely needed", async () => {
    const { visible } = await open();
    expect(visible()).toHaveLength(16);
    expect(visible()).toEqual(rows.filter((r) => r.group !== "rare").map((r) => r.id));
    fireEvent.click(screen.getByText("Rarely needed"));
    await waitFor(() => expect(visible()).toEqual(rows.filter((r) => r.id !== "older" && r.id !== "v1").map((r) => r.id)));
  });

  it("copies from the older VoiceFlow when asked, once", async () => {
    const { calls, find } = await open({}, { v1: true });
    fireEvent.click(screen.getByText("Rarely needed"));
    await waitFor(() => expect(find("v1")).toBeInTheDocument());
    expect(callsOf(calls, "importV1")).toHaveLength(0);
    fireEvent.click(screen.getByRole("button", { name: "Copy" }));
    expect(await screen.findByText("Copied 214 dictations and 1 meeting.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Copy" })).toBeNull();
  });

  it("says why nothing was copied, and can try again", async () => {
    await open({}, { v1: true, override: { importV1: () => { throw { code: "internal", message: "the disk is full" }; } } });
    fireEvent.click(screen.getByText("Rarely needed"));
    fireEvent.click(await screen.findByRole("button", { name: "Copy" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Nothing was copied: the disk is full");
    expect(screen.getByRole("button", { name: "Copy" })).toBeEnabled();
  });

  it.each([
    ["clipboard", ["apps"]],
    ["hands-free", ["talk"]],
    ["LLM", ["rewrite"]],
    ["gpu", ["model"]],
    ["  theme ", ["look"]],
    ["wayland", ["computer"]],
  ])("“%s” finds %j", async (query, found) => {
    const { search, visible } = await open();
    fireEvent.change(search, { target: { value: query } });
    expect(visible()).toEqual(found);
    fireEvent.change(search, { target: { value: "" } });
    expect(visible()).toHaveLength(16);
  });

  it("says so when nothing matches", async () => {
    const { search, visible } = await open();
    fireEvent.change(search, { target: { value: "zeppelin" } });
    expect(visible()).toEqual([]);
    expect(screen.getByRole("status")).toHaveTextContent("No setting matches “zeppelin”.");
  });

  it("works from the keyboard: / searches, Escape clears, Tab reaches the row, Space flips it", async () => {
    const user = userEvent.setup();
    const { search, visible, saved } = await open();
    await user.keyboard("/");
    expect(search).toHaveFocus();
    await user.keyboard("beep");
    expect(visible()).toEqual(["sounds"]);
    await user.tab();
    expect(screen.getByRole("switch", { name: "Sounds" })).toHaveFocus();
    await user.keyboard(" ");
    await waitFor(() => expect(saved()[0]?.audio.cues).toBe(false));
    await user.keyboard("{Control>}f{/Control}");
    expect(search).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(visible()).toHaveLength(16);
  });
});

describe("saving", () => {
  it("changes one field and keeps the rest", async () => {
    const { row, saved } = await open();
    fireEvent.click(row("fillers").getByRole("switch"));
    await waitFor(() => expect(saved()).toHaveLength(1));
    expect(saved()[0]).toEqual({ ...settingsFixture(), text: { ...settingsFixture().text, fillers: false } });
  });

  it("does not undo what the app changed in the meantime", async () => {
    let stored = settingsFixture();
    renderRoute("/settings", { override: { getSettings: () => stored, setSettings: ({ settings }) => (stored = deepMerge(stored, settings)) } });
    await screen.findByRole("searchbox");
    stored = { ...stored, stt: { ...stored.stt, model: "whisper-turbo-q4" } };
    fireEvent.click(screen.getByRole("switch", { name: "Sounds" }));
    await waitFor(() => expect(stored.audio.cues).toBe(false));
    expect(stored.stt.model).toBe("whisper-turbo-q4");
  });

  it("joins the two spoken commands in one switch", async () => {
    const { row, stored } = await open({ text: { scratch_that: true } });
    expect(row("commands").getByRole("switch")).toBeChecked();
    fireEvent.click(row("commands").getByRole("switch"));
    await waitFor(() => expect(stored().text).toMatchObject({ scratch_that: false, spoken_punctuation: false }));
    fireEvent.click(row("commands").getByRole("switch"));
    await waitFor(() => expect(stored().text).toMatchObject({ scratch_that: true, spoken_punctuation: true }));
  });

  it("joins the pill and its place in one list", async () => {
    const { row, stored } = await open();
    const list = row("pill").getByRole("combobox", { hidden: true });
    fireEvent.change(list, { target: { value: "Never" } });
    await waitFor(() => expect(stored().ui.overlay).toBe(false));
    fireEvent.change(list, { target: { value: "Top" } });
    await waitFor(() => expect(stored().ui).toMatchObject({ overlay: true, overlay_position: "Top" }));
  });

  it("turns the words in the pill off, and says so when there is no pill to show them", async () => {
    const { row, stored } = await open();
    expect(row("live").getByRole("switch")).toBeChecked();
    fireEvent.click(row("live").getByRole("switch"));
    await waitFor(() => expect(stored().ui.live_words).toBe(false));
    fireEvent.change(row("pill").getByRole("combobox", { hidden: true }), { target: { value: "Never" } });
    await waitFor(() => expect(row("live").getByText("The pill is off, so there is nowhere to show them.")).toBeTruthy());
  });

  it("asks before a shorter time deletes dictations", async () => {
    const { calls, row, saved } = await open({}, { override: { historyRetentionPreview: () => 4 } });
    const list = row("retention").getByRole("combobox");
    fireEvent.change(list, { target: { value: "Days7" } });
    expect(await row("retention").findByText(/This will delete 4 dictations/)).toBeInTheDocument();
    expect(callsOf(calls, "historyRetentionPreview")[0].args).toEqual({ retention: "Days7" });
    fireEvent.click(row("retention").getByRole("button", { name: "Cancel" }));
    expect(row("retention").queryByText(/This will delete/)).not.toBeInTheDocument();
    expect(saved()).toHaveLength(0);
    fireEvent.change(list, { target: { value: "Days30" } });
    fireEvent.click(await row("retention").findByRole("button", { name: "Delete 4" }));
    await waitFor(() => expect(saved().at(-1)?.history.retention).toBe("Days30"));
    fireEvent.change(list, { target: { value: "Forever" } });
    await waitFor(() => expect(saved().at(-1)?.history.retention).toBe("Forever"));
    expect(callsOf(calls, "historyRetentionPreview")).toHaveLength(2);
  });

  it("erases only after ERASE is typed", async () => {
    const { calls, row } = await open({}, { override: { resetAll: () => { throw { code: "internal", message: "stays" }; } } });
    fireEvent.click(row("erase").getByRole("button", { name: "Erase…", hidden: true }));
    const go = row("erase").getByRole("button", { name: "Erase everything", hidden: true });
    expect(go).toBeDisabled();
    fireEvent.change(row("erase").getByRole("textbox", { hidden: true }), { target: { value: "ERASE" } });
    fireEvent.click(go);
    await waitFor(() => expect(callsOf(calls, "resetAll")[0].args).toEqual({ confirm: "RESET", models: false }));
    expect(await row("erase").findByText("Nothing was erased. stays")).toBeInTheDocument();
  });

  it("asks about the speech models, and names what could not be erased", async () => {
    const stays = "The key for Groq is still stored: the key store is locked.";
    const { calls, row } = await open({}, { override: { resetAll: () => ({ left: [stays] }) } });
    fireEvent.click(row("erase").getByRole("button", { name: "Erase…", hidden: true }));
    fireEvent.click(row("erase").getByRole("switch", { name: "Delete the speech models too", hidden: true }));
    fireEvent.change(row("erase").getByRole("textbox", { hidden: true }), { target: { value: "ERASE" } });
    fireEvent.click(row("erase").getByRole("button", { name: "Erase everything", hidden: true }));
    expect(await row("erase").findByText(stays)).toBeInTheDocument();
    expect(callsOf(calls, "resetAll").map((c) => c.args)).toEqual([{ confirm: "RESET", models: true }]);
    expect(row("erase").getByRole("button", { name: "Start over", hidden: true })).toBeInTheDocument();
  });
});

describe("the talk key", () => {
  it("is one key, and an old hands-free key keeps working until its owner removes it", async () => {
    const { row, stored } = await open();
    expect(row("talk").getByRole("button", { name: "Talk: Ctrl+Super. Change" })).toBeInTheDocument();
    expect(row("talk").getByText(/also works/)).toBeInTheDocument();
    fireEvent.click(row("talk").getByRole("button", { name: /^Talk:/ }));
    press(F8);
    await waitFor(() => expect(stored().hotkeys).toMatchObject({ hold: [{ F: 8 }], toggle: ["Ctrl", "Alt", { Char: "d" }] }));
    fireEvent.click(row("talk").getByRole("button", { name: "Stop using Ctrl+Alt+D" }));
    await waitFor(() => expect(stored().hotkeys).toMatchObject({ hold: [{ F: 8 }], toggle: null }));
    expect(row("talk").queryByText(/also works/)).not.toBeInTheDocument();
  });

  it("shows a hands-free key that is the only one, and replaces it", async () => {
    const { row, stored } = await open({ hotkeys: { hold: null } });
    fireEvent.click(row("talk").getByRole("button", { name: "Talk: Ctrl+Alt+D. Change" }));
    press(F8);
    await waitFor(() => expect(stored().hotkeys).toMatchObject({ hold: [{ F: 8 }], toggle: null }));
  });

  it("takes over the hands-free key when both are set to the same", async () => {
    const { row, stored } = await open({ hotkeys: { toggle: [{ F: 8 }] } });
    fireEvent.click(row("talk").getByRole("button", { name: /^Talk:/ }));
    press(F8);
    await waitFor(() => expect(stored().hotkeys).toMatchObject({ hold: [{ F: 8 }], toggle: null }));
  });

  it("cannot be taken away, and says who has a key already", async () => {
    const { row, saved } = await open({ hotkeys: { fix_last: [{ F: 8 }] } });
    expect(row("talk").queryByRole("button", { name: "Clear" })).not.toBeInTheDocument();
    fireEvent.click(row("talk").getByRole("button", { name: /^Talk:/ }));
    press(F8);
    expect(await screen.findByText("F8 is already the key for “Fix the last one”.")).toBeInTheDocument();
    expect(saved()).toHaveLength(0);
  });

  it("says when the desktop does not pass the key on", async () => {
    const { row } = await open();
    expect(row("talk").getByText("Hold it and talk, or tap it once to start and again to finish.")).toBeInTheDocument();
    expect(await row("talk").findByText(/needs one change/)).toBeInTheDocument();
    expect(row("talk").getByRole("link", { name: "See how" })).toHaveAttribute("href", "/settings/computer");
  });
});

describe("a file from an old version with every field changed", () => {
  it("opens, keeps every key, and one change leaves the rest alone", async () => {
    const { row, stored } = await open(OLD);
    const before = stored();
    expect(row("talk").getByRole("button", { name: "Talk: Alt+Space. Change" })).toBeInTheDocument();
    expect(row("talk").getByRole("button", { name: "Stop using Ctrl+Shift+F9" })).toBeInTheDocument();
    expect(row("languages").getByRole("button", { name: /^Key for your second language: Ctrl\+Alt/ })).toBeInTheDocument();
    expect(row("languages").getByRole("combobox", { name: "Second language" })).toHaveDisplayValue("French");
    fireEvent.click(row("sounds").getByRole("switch"));
    await waitFor(() => expect(stored()).toEqual({ ...before, audio: { ...before.audio, cues: true } }));
  });

  it("has no control for meetings, and leaves what was stored for them alone", async () => {
    const { row, stored } = await open(OLD);
    expect(fields.filter((f) => f.path.startsWith("meetings.")).map((f) => f.as)).toEqual(Array(8).fill("automatic"));
    expect(screen.queryByRole("group", { name: /meeting/i })).not.toBeInTheDocument();
    for (const role of ["switch", "combobox", "textbox"]) expect(screen.queryByRole(role, { name: /meeting|summar|transcri|title/i })).not.toBeInTheDocument();
    fireEvent.click(row("fillers").getByRole("switch"));
    await waitFor(() => expect(stored().text.fillers).toBe(true));
    expect(stored().meetings).toEqual(OLD.meetings);
  });

  it("names the old choices that still apply, and drops them on request, with a way back", async () => {
    const { row, search, visible, stored } = await open(OLD);
    const before = stored();
    fireEvent.change(search, { target: { value: "clipboard" } });
    expect(visible()).toEqual(["apps", "older"]);
    const kept = fields.flatMap((f) => (f.as === "automatic" && f.kept ? [f.kept.says] : []));
    for (const says of kept) expect(row("older").getByText(says)).toBeInTheDocument();
    fireEvent.click(row("older").getByRole("button", { name: "Let VoiceFlow decide" }));
    await waitFor(() => expect(stored().output).toMatchObject({ mode: "Paste", chord: "Auto", restore_clipboard: true, prepend_space: false, append_space: true }));
    expect(stored().hotkeys).toEqual({ ...before.hotkeys, method: "Auto" });
    fireEvent.click(await screen.findByRole("button", { name: "Undo" }));
    await waitFor(() => expect(stored()).toEqual(before));
  });
});

describe("rewriting", () => {
  it("asks for a service, then finds its model and says whether it answers", async () => {
    const { row, stored } = await open();
    expect(row("rewrite").queryByRole("combobox")).not.toBeInTheDocument();
    fireEvent.click(row("rewrite").getByRole("switch"));
    expect(await row("rewrite").findByText("Pick a service to start.")).toBeInTheDocument();
    fireEvent.change(row("rewrite").getByRole("combobox", { name: "Service" }), { target: { value: "ollama" } });
    expect(await row("rewrite").findByText(/^Ollama answered/)).toBeInTheDocument();
    expect(stored().text.cleanup).toMatchObject({ enabled: true, provider: "ollama", model: "qwen3:4b" });
  });

  it("keeps a stored model that the service still has, and never sends it to another service", async () => {
    const { row, stored } = await open({ text: { cleanup: { enabled: true, provider: "ollama", model: "llama3.2:3b" } } });
    fireEvent.click(await row("rewrite").findByRole("button", { name: "Check" }));
    expect(await row("rewrite").findByText(/^Ollama answered/)).toBeInTheDocument();
    expect(stored().text.cleanup.model).toBe("llama3.2:3b");
    fireEvent.change(row("rewrite").getByRole("combobox", { name: "Service" }), { target: { value: "openai" } });
    await waitFor(() => expect(stored().text.cleanup).toMatchObject({ provider: "openai", model: "gpt-5-mini" }));
  });

  it("waits for a key where one is needed, and says why a check failed", async () => {
    const { calls, row } = await open({}, { override: { providerTest: () => { throw { code: "llm", message: "401: wrong key" }; } } });
    fireEvent.click(row("rewrite").getByRole("switch"));
    fireEvent.change(await row("rewrite").findByRole("combobox", { name: "Service" }), { target: { value: "anthropic" } });
    const key = await row("rewrite").findByLabelText("Key from Anthropic");
    expect(row("rewrite").getByText(/needs a key/)).toBeInTheDocument();
    expect(callsOf(calls, "providerTest")).toHaveLength(0);
    fireEvent.change(key, { target: { value: "sk-1" } });
    fireEvent.submit(key.closest("form")!);
    expect(await row("rewrite").findByText(/Anthropic didn't answer\. 401: wrong key/)).toBeInTheDocument();
    expect(callsOf(calls, "providerUpsert")[0].args).toMatchObject({ apiKey: "sk-1" });
  });

  it("adds a service at another address", async () => {
    const { calls, row, stored } = await open();
    fireEvent.click(row("rewrite").getByRole("switch"));
    fireEvent.change(await row("rewrite").findByRole("combobox", { name: "Service" }), { target: { value: "+" } });
    fireEvent.change(row("rewrite").getByRole("textbox", { name: "Name" }), { target: { value: "Office server" } });
    fireEvent.change(row("rewrite").getByRole("textbox", { name: "Web address" }), { target: { value: "http://10.0.0.2:8000/v1" } });
    fireEvent.click(row("rewrite").getByRole("button", { name: "Add" }));
    await waitFor(() => expect(stored().text.cleanup.provider).toBe("office-server"));
    expect(callsOf(calls, "providerUpsert")[0].args).toMatchObject({ provider: { id: "office-server", kind: "OpenAiCompatible", base_url: "http://10.0.0.2:8000/v1" } });
    expect(await row("rewrite").findByRole("button", { name: "Remove Office server" })).toBeInTheDocument();
  });

  it.each([
    [["qwen3:4b", "llama3.2:3b"], "qwen3:4b"],
    [["nomic-embed-text", "gemma3:4b"], "gemma3:4b"],
    [["whisper-1", "gpt-5", "gpt-5-nano", "gpt-5-mini", "gpt-5-mini-2025-08-07", "gpt-4o-mini-tts", "o4-mini", "gpt-4.1-mini"], "gpt-5-mini"],
    [["gemini-2.5-pro", "gemini-2.5-flash"], "gemini-2.5-flash"],
    [["text-embedding-3-small"], null],
    [[], null],
  ])("picks a quick text model from %j", (ids, picked) => {
    expect(pickModel(ids)).toBe(picked);
  });
});

it("tests the microphone only while asked", async () => {
  const { calls, row, unmount } = await open();
  expect(callsOf(calls, "micTest")).toHaveLength(0);
  fireEvent.click(row("microphone").getByRole("button", { name: "Test" }));
  await waitFor(() => expect(callsOf(calls, "micTest").map((c) => c.args)).toEqual([{ on: true }]));
  expect(row("microphone").getByText("Say something…")).toBeInTheDocument();
  unmount();
  await waitFor(() => expect(callsOf(calls, "micTest").at(-1)?.args).toEqual({ on: false }));
});

it("captures chords in normalized order", () => {
  const keys = [keyFromEvent({ key: "Meta", code: "MetaLeft" }), keyFromEvent({ key: "Control", code: "ControlLeft" }), keyFromEvent({ key: "K", code: "KeyK" })];
  expect(normalizeChord(keys.filter((k) => k !== null))).toEqual(["Ctrl", "Super", { Char: "k" }]);
  expect(keyFromEvent({ key: "F9", code: "F9" })).toEqual({ F: 9 });
});

describe("staying offline", () => {
  it("is off at first, says what it stops, and is one switch", async () => {
    const { row, stored } = await open();
    const sw = row("offline").getByRole("switch", { name: "Stay offline" });
    expect(sw).not.toBeChecked();
    expect(row("offline").getByText(/Downloading speech models, Rewrite with AI, summaries of meetings and looking for updates/)).toBeInTheDocument();
    fireEvent.click(sw);
    await waitFor(() => expect(stored().general.offline).toBe(true));
  });

  it("says it next to Check, and asks no service anything", async () => {
    const { calls, row } = await open({ general: { offline: true }, text: { cleanup: { enabled: true, provider: "ollama", model: "" } } });
    const check = await row("rewrite").findByRole("button", { name: "Check" });
    expect(check).toBeDisabled();
    expect(check).toHaveAccessibleDescription(/“Stay offline” is on/);
    expect(row("rewrite").getByText(/^Paused while VoiceFlow stays offline/)).toBeInTheDocument();
    fireEvent.change(row("rewrite").getByRole("combobox", { name: "Service" }), { target: { value: "" } });
    fireEvent.change(row("rewrite").getByRole("combobox", { name: "Service" }), { target: { value: "ollama" } });
    await waitFor(() => expect(callsOf(calls, "setSettings")).toHaveLength(2));
    expect([...callsOf(calls, "providerTest"), ...callsOf(calls, "providerModels")]).toHaveLength(0);
  });
});

describe("Pasting", () => {
  it.each(["copy", "asks"] as const)("says at the top that this desktop can't paste yet (%s)", async (desktop) => {
    await open({}, { override: { getCapabilities: () => desktopFixture(desktop) } });
    expect(await screen.findByRole("link", { name: "See what to do" })).toHaveAttribute("href", expect.stringContaining("/settings/computer"));
  });

  it("says nothing where it works", async () => {
    await open({}, { override: { getCapabilities: () => desktopFixture("ready") } });
    await screen.findByText("Same as the system");
    expect(screen.queryByRole("link", { name: "See what to do" })).not.toBeInTheDocument();
  });
});

describe("updates", () => {
  const say = (state: UpdateState) => ({ override: { updates: () => updatesFixture(state) } });

  it("is one row: a switch, the last check and Check now", async () => {
    const { calls, row, stored } = await open();
    expect(await row("updates").findByText(/^This is version 2\.0\.0\. Last checked: /)).toBeInTheDocument();
    fireEvent.click(row("updates").getByRole("button", { name: "Check now" }));
    await waitFor(() => expect(callsOf(calls, "updateCheck")).toHaveLength(1));
    expect(await row("updates").findByText("There is no newer version for you to get.")).toBeInTheDocument();
    fireEvent.click(row("updates").getByRole("switch", { name: "Updates" }));
    await waitFor(() => expect(stored().general.updates).toBe(false));
  });

  it("says what is sent and what stays here", async () => {
    const { row } = await open();
    expect(row("updates").getByText(/says only which version you have.*sees your internet address.*never sent/)).toBeInTheDocument();
  });

  it("follows a download, which waits while the user talks", async () => {
    const { row } = await open();
    const at = (paused: boolean) => events.updateEvent.emit(updatesFixture({ Downloading: { version: "2.1.0", done: 50_000_000, total: 100_000_000, paused } }));
    await row("updates").findByRole("button", { name: "Check now" });
    await act(() => at(false));
    expect(await row("updates").findByRole("progressbar")).toHaveAttribute("aria-valuenow", "50");
    expect(row("updates").getByRole("button", { name: "Check now" })).toBeDisabled();
    await act(() => at(true));
    expect(row("updates").getByText("Version 2.1.0 waits until you are done.")).toBeInTheDocument();
  });

  it("installs a ready one only when asked, and says why it could not", async () => {
    const { calls, row } = await open({}, { override: { ...say({ Ready: { version: "2.1.0" } }).override, updateInstall: () => { throw { code: "busy", message: "Not while you are recording." }; } } });
    expect(await row("updates").findByText("Version 2.1.0 is ready. It is installed when you quit VoiceFlow.")).toBeInTheDocument();
    expect(callsOf(calls, "updateInstall")).toHaveLength(0);
    fireEvent.click(row("updates").getByRole("button", { name: "Install and restart" }));
    expect(await row("updates").findByRole("alert")).toHaveTextContent("Not while you are recording.");
    expect(row("updates").getByRole("button", { name: "Install and restart" })).toBeEnabled();
  });

  it("does not promise to install on quit while updates are off", async () => {
    const { row } = await open({ general: { updates: false } }, say({ Ready: { version: "2.1.0" } }));
    expect(await row("updates").findByText(/^Version 2\.1\.0 is ready\. Updates are off/)).toBeInTheDocument();
  });

  it("links to a version this copy can't install", async () => {
    const link = "https://github.com/infiniV/VoiceFlow/releases/tag/v2.1.0";
    const { row } = await open({}, say({ Available: { version: "2.1.0", link } }));
    expect(await row("updates").findByRole("link", { name: "Get version 2.1.0" })).toHaveAttribute("href", link);
    expect(row("updates").queryByRole("button", { name: /Install/ })).not.toBeInTheDocument();
    expect(await screen.findByText("VoiceFlow 2.1.0 is available.")).toBeInTheDocument();
  });

  it.each([
    ["NotInstalled", /built from source/],
    ["NoKey", /no key to check updates with/],
    ["PackageManager", /package manager updates VoiceFlow/],
  ] as const)("has nothing to press when it is off (%s)", async (why, words) => {
    const { row } = await open({}, say({ Off: why }));
    expect(await row("updates").findByText(words)).toBeInTheDocument();
    expect(row("updates").queryByRole("button")).not.toBeInTheDocument();
    expect(row("updates").queryByRole("switch")).not.toBeInTheDocument();
  });

  it("does not look while VoiceFlow stays offline", async () => {
    const { row } = await open({ general: { offline: true } });
    const check = await row("updates").findByRole("button", { name: "Check now" });
    expect(check).toBeDisabled();
    expect(check).toHaveAccessibleDescription(/doesn't look for updates/);
  });
});
