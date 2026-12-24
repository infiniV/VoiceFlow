import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import type { Outcome } from "@/lib/bindings";
import { events } from "@/lib/bindings";
import { histories, historyFixture, record } from "@/mock/fixtures";
import { callsOf, renderRoute } from "@/test/render";

const LAST = "Can you deploy the cooper net ease cluster before the standup tomorrow?";
const FIXED = "Can you deploy the Kubernetes cluster before the standup tomorrow?";

const latest = () => screen.findByRole("article", { name: "Latest dictation" });
const button = (within_: HTMLElement, name: string | RegExp) => within(within_).getByRole("button", { name });
const names = (el: HTMLElement) => within(el).queryAllByRole("button").map((b) => b.textContent);
const clipboard = { writeText: vi.fn(async () => {}) };
const played = vi.fn();

beforeEach(() => {
  clipboard.writeText.mockClear();
  played.mockClear();
  vi.stubGlobal("navigator", Object.assign(Object.create(navigator), { clipboard }));
  HTMLMediaElement.prototype.pause = () => {};
  HTMLMediaElement.prototype.play = function (this: HTMLMediaElement) {
    played(this.currentTime);
    return Promise.resolve();
  };
});

describe("the latest take", () => {
  it("renders a 140-word take as paragraphs with their times", async () => {
    const { calls } = renderRoute("/", { history: histories.long() });
    const take = await latest();
    expect(take).toHaveTextContent("1:48, 140 words");
    const times = within(take).getAllByRole("button", { name: /^Play from/ });
    expect(times.map((t) => t.textContent)).toEqual(["0:00", "0:31", "1:04", "1:37"]);
    const starts = times.map((t) => t.parentElement!.querySelector("p")!.textContent!.split(" ")[0]);
    expect(starts).toEqual(["The", "Before", "Then", "When"]);
    fireEvent.click(times[2]);
    await waitFor(() => expect(played).toHaveBeenCalledWith(64));
    expect(callsOf(calls, "historyAudio")[0].args).toEqual({ id: 24 });
    fireEvent.click(button(take, "Copy"));
    const text = histories.long()[0].pasted;
    expect(clipboard.writeText).toHaveBeenCalledWith(text);
  });

  it("renders a take without times as one paragraph, and does not offer lost audio", async () => {
    const long = histories.long()[0];
    renderRoute("/", { history: [{ ...long, pauses: [], has_audio: false }] });
    const take = await latest();
    expect(within(take).getByText(/^The upload queue.*unsure about\.$/)).toBeInTheDocument();
    expect(names(take)).toEqual(["Copy", "Fix a word", "Star", "Delete"]);
  });

  it("shows the times as plain text when the audio is gone", async () => {
    renderRoute("/", { history: [{ ...histories.long()[0], has_audio: false }] });
    expect(await screen.findByText("1:04")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Play/ })).not.toBeInTheDocument();
  });

  it("plays and stops", async () => {
    renderRoute("/");
    fireEvent.click(button(await latest(), "Play"));
    await waitFor(() => expect(played).toHaveBeenCalledTimes(1));
    fireEvent.click(await screen.findByRole("button", { name: "Stop" }));
    expect(button(await latest(), "Play")).toBeInTheDocument();
  });

  it("is read again when a take ends, and a take still running does not cover it", async () => {
    let items = historyFixture();
    renderRoute("/", { override: { historyList: () => ({ items, total: items.length }) } });
    expect(await latest()).toHaveTextContent(LAST);
    items = [record(41, 0, "", { outcome: null, ended_at: null }), ...items];
    await act(() => events.takeEvent.emit({ id: 12, outcome: "Delivered", notice: null }));
    const running = await screen.findByText("Still listening, or writing it down.");
    expect(await latest()).toHaveTextContent(LAST);
    expect(names(running.closest("li")!)).toEqual([]);
  });

  it("star toggles saved", async () => {
    const { calls } = renderRoute("/");
    fireEvent.click(button(await latest(), "Star"));
    await waitFor(() => expect(callsOf(calls, "historySetSaved")[0]?.args).toEqual({ id: 12, saved: true }));
    expect(button(await latest(), "Unstar")).toBeInTheDocument();
  });

  it("deleting one moves the keyboard to the next", async () => {
    const { calls } = renderRoute("/");
    fireEvent.click(button(await latest(), "Delete"));
    await waitFor(() => expect(callsOf(calls, "historyDelete")[0]?.args).toEqual({ id: 12 }));
    await waitFor(() => expect(screen.queryByText(LAST)).not.toBeInTheDocument());
    await waitFor(async () => expect((await latest()).contains(document.activeElement)).toBe(true));
  });
});

describe("where the text went", () => {
  it("is said for every take, and nothing is claimed about one from before", async () => {
    renderRoute("/", {
      history: [
        record(5, 1, "One."),
        record(4, 2, "Two.", { sent_to: { Service: "Groq" }, after_llm: null }),
        record(3, 3, "Three."),
        record(2, 4, "Four.", { sent_to: "Unknown" }),
        record(1, 5, "Five.", { sent_to: "Unknown", after_llm: "Five." }),
      ],
    });
    const lead = await screen.findByRole("article", { name: "Latest dictation" });
    expect(lead).toHaveTextContent("Stayed on this machine.");
    const said = (id: number) => document.querySelector(`li[data-take="${id}"]`)!.textContent!.match(/Stayed on this machine|Text sent to (Groq|an AI service)/)?.[0];
    expect([4, 3, 2, 1].map(said)).toEqual(["Text sent to Groq", "Stayed on this machine", undefined, "Text sent to an AI service"]);
  });
});

describe("a take with nothing pasted", () => {
  const KEPT = ["Quiet", "TimeLimit", "MicLost", "DiskError", "Restart", "Retry"] as const;
  const EMPTY = ["NoSpeech", "DeadMic", "MissedSpeech"] as const;
  const blank: Outcome[] = ["Delivered", "Cancelled", "TooShort", { Failed: { error: "the speech worker stopped" } }, ...EMPTY.map((why) => ({ Empty: { why } }))];
  const withText: Outcome[] = ["Cancelled", { Failed: { error: "the paste did not finish" } }, ...KEPT.map((why) => ({ Kept: { why } }))];

  it("offers Try again and Play when it failed", async () => {
    renderRoute("/", { history: histories.failed() });
    const take = await latest();
    expect(take).toHaveTextContent(/No text came back\. Your recording is safe, and kept until (today|tomorrow) \d\d:\d\d\./);
    expect(names(take)).toEqual(["Try again", "Play", "Star", "Delete"]);
  });

  it("offers neither when there is no recording", async () => {
    renderRoute("/", { history: [{ ...histories.failed()[0], has_audio: false }] });
    const take = await latest();
    expect(take).toHaveTextContent("There is no recording of it.");
    expect(names(take)).toEqual(["Star", "Delete"]);
  });

  it("says something different for every outcome, in the row and at the top", async () => {
    const rows = [...blank.map((outcome, i) => record(100 + i, 10 + i, "", { outcome })), ...withText.map((outcome, i) => record(200 + i, 30 + i, `Text number ${i}.`, { outcome }))];
    const { unmount } = renderRoute("/", { history: [record(1, 1, "Fine."), ...rows] });
    await screen.findByText("Text number 0.");
    const said = rows.map((r) => {
      const what = document.querySelector(`[data-take="${r.id}"] .what`)?.textContent ?? "";
      expect(what.length, JSON.stringify(r.outcome)).toBeGreaterThan(12);
      return what;
    });
    expect(new Set(said).size).toBe(rows.length);
    unmount();
    for (const r of rows) {
      const view = renderRoute("/", { history: [r] });
      expect((await latest()).querySelector(".what")?.textContent).toBeTruthy();
      view.unmount();
    }
  });

  it("puts the second try in the row, offers Copy and pastes nothing", async () => {
    const { calls } = renderRoute("/", { history: histories.failed() });
    fireEvent.click(button(await latest(), "Try again"));
    expect(await screen.findByText("Text from the second try.")).toBeInTheDocument();
    const take = await latest();
    expect(take).toHaveTextContent("Written on the second try. It was not pasted.");
    expect(button(take, "Copy")).toHaveClass("main");
    expect(callsOf(calls, "historyRetranscribe")[0].args).toEqual({ id: 31, model: null });
    expect(calls.filter((c) => /paste|fixLast|historyEdit/i.test(c.command))).toEqual([]);
    expect(clipboard.writeText).not.toHaveBeenCalled();
    fireEvent.click(button(take, "Copy"));
    expect(clipboard.writeText).toHaveBeenCalledWith("Text from the second try.");
  });

  it.each([
    ["no_speech", "There are still no words in it."],
    ["model_missing", "The speech model is not downloaded."],
    ["no_audio", "The recording is gone."],
    ["busy", "It is still being written down."],
    ["internal", "it broke"],
  ])("says why a second try gave nothing: %s", async (code, says) => {
    renderRoute("/", {
      history: histories.failed(),
      override: {
        historyRetranscribe: () => {
          throw { code, message: "it broke" };
        },
      },
    });
    fireEvent.click(button(await latest(), "Try again"));
    expect(await screen.findByRole("alert")).toHaveTextContent(says);
  });
});

describe("a second try of a take that has text", () => {
  it("shows what changed, offers Copy, and changes the text only when asked", async () => {
    const { calls } = renderRoute("/");
    fireEvent.click(button(await latest(), "Try again"));
    const second = await screen.findByRole("region", { name: "Second try" });
    expect(second.querySelector("ins")?.textContent).toBe("Kubernetes");
    expect(second.querySelector("del")?.textContent).toBe("cooper net ease");
    expect(calls.filter((c) => /paste|fixLast|historyEdit/i.test(c.command))).toEqual([]);
    expect(clipboard.writeText).not.toHaveBeenCalled();
    fireEvent.click(button(second, "Copy"));
    expect(clipboard.writeText).toHaveBeenCalledWith(FIXED);
    fireEvent.click(button(second, "Use this text"));
    await waitFor(() => expect(callsOf(calls, "historyEdit")[0]?.args).toEqual({ id: 12, fin: FIXED }));
    expect(await screen.findByText(/for “cooper net ease”\?/)).toBeInTheDocument();
    expect(callsOf(calls, "suggestionAnswer")).toHaveLength(0);
  });

  it("says so when nothing changed", async () => {
    renderRoute("/", { override: { historyRetranscribe: () => LAST } });
    fireEvent.click(button(await latest(), "Try again"));
    expect(await screen.findByText("The second try says the same.")).toBeInTheDocument();
  });
});

describe("fixing a word", () => {
  it("the fix key opens the latest text in edit, with the cursor in it", async () => {
    const { calls } = renderRoute("/fix");
    const box = await screen.findByLabelText<HTMLTextAreaElement>("Fix this dictation");
    expect(box.value).toBe(LAST);
    await waitFor(() => expect(document.activeElement).toBe(box));
    expect((await latest()).contains(box)).toBe(true);
    fireEvent.change(box, { target: { value: FIXED } });
    fireEvent.keyDown(box, { key: "Enter" });
    await waitFor(() => expect(callsOf(calls, "fixLastApply")[0]?.args).toEqual({ id: 12, fin: FIXED }));
    expect(await screen.findByText(/for “cooper net ease”\?/)).toBeInTheDocument();
    expect(callsOf(calls, "suggestionAnswer")).toHaveLength(0);
    fireEvent.click(screen.getByRole("button", { name: "Yes" }));
    expect(await screen.findByText("From now on “cooper net ease” becomes “Kubernetes”.")).toBeInTheDocument();
    expect(callsOf(calls, "suggestionAnswer")[0]?.args).toMatchObject({ yes: true });
    expect(await latest()).toHaveTextContent(FIXED);
  });

  it("the fix key opens a take that failed with Try again ready", async () => {
    const { calls } = renderRoute("/fix", { history: histories.failed() });
    const again = button(await latest(), "Try again");
    await waitFor(() => expect(document.activeElement).toBe(again));
    expect(screen.queryByLabelText("Fix this dictation")).not.toBeInTheDocument();
    expect(callsOf(calls, "historyRetranscribe")).toHaveLength(0);
  });

  it("the fix key skips a cancelled take", async () => {
    renderRoute("/fix", { history: [{ ...histories.failed()[0], outcome: "Cancelled" }, ...historyFixture()] });
    expect((await screen.findByLabelText<HTMLTextAreaElement>("Fix this dictation")).value).toBe(LAST);
  });

  it("the fix key says so when there is nothing to fix", async () => {
    renderRoute("/fix", { history: [] });
    expect(await screen.findByText(/Nothing to fix yet/)).toBeInTheDocument();
  });

  it("several lines need Ctrl+Enter", async () => {
    const { calls } = renderRoute("/fix");
    const box = await screen.findByLabelText("Fix this dictation");
    fireEvent.change(box, { target: { value: "line one\nline two" } });
    fireEvent.keyDown(box, { key: "Enter" });
    expect(callsOf(calls, "fixLastApply")).toHaveLength(0);
    fireEvent.keyDown(box, { key: "Enter", ctrlKey: true });
    await waitFor(() => expect(callsOf(calls, "fixLastApply")[0]?.args).toEqual({ id: 12, fin: "line one\nline two" }));
  });

  it("Esc changes nothing and goes back to the button", async () => {
    const { calls } = renderRoute("/");
    fireEvent.click(button(await latest(), "Fix a word"));
    const box = screen.getByLabelText("Fix this dictation");
    fireEvent.change(box, { target: { value: "something else" } });
    fireEvent.keyDown(box, { key: "Escape" });
    expect(await latest()).toHaveTextContent(LAST);
    expect(callsOf(calls, "fixLastApply")).toHaveLength(0);
    expect(document.activeElement).toBe(button(await latest(), "Fix a word"));
  });

  it("a new take does not throw away what is being typed", async () => {
    let items = historyFixture();
    renderRoute("/", { override: { historyList: () => ({ items, total: items.length }) } });
    fireEvent.click(button(await latest(), "Fix a word"));
    fireEvent.change(screen.getByLabelText("Fix this dictation"), { target: { value: "half a fix" } });
    items = [record(41, 0, "A newer one."), ...items];
    await act(() => events.takeEvent.emit({ id: 41, outcome: "Delivered", notice: null }));
    expect(await latest()).toHaveTextContent("A newer one.");
    expect(screen.getByLabelText<HTMLTextAreaElement>("Fix this dictation").value).toBe("half a fix");
  });
});

describe("older takes", () => {
  it("search shows the sentence around the match", async () => {
    const { calls } = renderRoute("/", { history: histories.long() });
    await latest();
    fireEvent.change(screen.getByLabelText("Find something you said"), { target: { value: "expiry" } });
    const hit = await screen.findByText("expiry");
    expect(hit.tagName).toBe("MARK");
    expect(hit.closest("p")).toHaveTextContent(/^… Then fix it by storing the lease expiry in the jobs table, not in the worker\. …$/);
    expect(callsOf(calls, "historyList").at(-1)?.args).toMatchObject({ query: { search: "expiry" } });
    expect(screen.queryByRole("article")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Show all 140 words" }));
    expect(screen.getByText(/The upload queue/)).toBeInTheDocument();
  });

  it("an old list never shows as the result of a new search", async () => {
    const all = histories.long();
    let answer = () => {};
    renderRoute("/", {
      history: all,
      override: {
        historyList: (args) =>
          (args as { query: { search: string | null } }).query.search
            ? new Promise((done) => (answer = () => done({ items: [], total: 0 })))
            : { items: all, total: all.length },
      },
    });
    await latest();
    fireEvent.change(screen.getByLabelText("Find something you said"), { target: { value: "expiry" } });
    await act(() => new Promise((r) => setTimeout(r, 300)));
    expect(screen.queryByRole("heading", { name: "Found" })).not.toBeInTheDocument();
    expect(document.querySelector("mark")).toBeNull();
    await act(async () => answer());
    expect(await screen.findByText("No dictation contains “expiry”.")).toBeInTheDocument();
  });

  it("a slow answer to an old search does not replace a newer one", async () => {
    const all = histories.long();
    const answers: Record<string, () => void> = {};
    renderRoute("/", {
      override: {
        historyList: (args) => {
          const { search } = (args as { query: { search: string | null } }).query;
          if (!search) return { items: all, total: all.length };
          return new Promise((done) => (answers[search] = () => done({ items: [], total: 0 })));
        },
      },
    });
    await latest();
    const find = screen.getByLabelText("Find something you said");
    fireEvent.change(find, { target: { value: "first" } });
    await waitFor(() => expect(answers.first).toBeDefined());
    fireEvent.change(find, { target: { value: "second" } });
    await waitFor(() => expect(answers.second).toBeDefined());
    await act(async () => answers.second());
    await act(async () => answers.first());
    expect(screen.getByText("No dictation contains “second”.")).toBeInTheDocument();
  });

  it("says when nothing matches", async () => {
    renderRoute("/");
    await latest();
    fireEvent.change(screen.getByLabelText("Find something you said"), { target: { value: "zeppelin" } });
    expect(await screen.findByText("No dictation contains “zeppelin”.")).toBeInTheDocument();
  });

  it("the slash key goes to search", async () => {
    renderRoute("/");
    await latest();
    fireEvent.keyDown(document.body, { key: "/" });
    expect(document.activeElement).toBe(screen.getByLabelText("Find something you said"));
  });

  it("opens and closes a long one", async () => {
    renderRoute("/", { history: histories.long() });
    const show = await screen.findByRole("button", { name: "Show all 74 words" });
    expect(show).toHaveAttribute("aria-expanded", "false");
    fireEvent.click(show);
    expect(screen.getByRole("button", { name: "Show less" })).toHaveAttribute("aria-expanded", "true");
  });

  it("an empty history says how to start", async () => {
    renderRoute("/", { history: histories.empty() });
    expect(await screen.findByText("Nothing here yet.")).toBeInTheDocument();
  });

  it("says when the history cannot be read", async () => {
    renderRoute("/", {
      override: {
        historyList: () => {
          throw { code: "internal", message: "database disk image is malformed" };
        },
      },
    });
    expect(await screen.findByRole("alert")).toHaveTextContent("Your dictations couldn't be opened");
  });
});
