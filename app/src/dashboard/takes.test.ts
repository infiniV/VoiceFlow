import { describe, expect, it } from "vitest";
import { histories, record } from "@/mock/fixtures";
import { excerpt, marks, paragraphs, wantsRetry, whatHappened, wordDiff } from "@/dashboard/takes";
import type { Take } from "@/dashboard/takes";

const cut = (t: Take) => paragraphs(t).map((p) => `${p.at_ms} ${p.text}`);

describe("paragraphs", () => {
  const raw = "Um so look at the build first. Then fix the test in lease dot go. Um and tell me when it works.";
  const take = (shown: string, extra: Partial<Take> = {}): Take => record(1, 1, shown, { raw, pauses: [{ word: 7, at_ms: 9_000 }, { word: 15, at_ms: 21_000 }], ...extra });

  it("finds the pauses again after the rules removed words", () => {
    expect(cut(take("So look at the build first. Then fix the test in lease.go. And tell me when it works."))).toEqual([
      "0 So look at the build first.",
      "9000 Then fix the test in lease.go.",
      "21000 And tell me when it works.",
    ]);
  });

  it("leaves out a pause it cannot place, and keeps every word", () => {
    const rewritten = "Look at the build first. Then fix the test in lease.go. Report back.";
    expect(cut(take(rewritten))).toEqual(["0 Look at the build first.", "9000 Then fix the test in lease.go. Report back."]);
    expect(cut(take("Something else entirely."))).toEqual(["0 Something else entirely."]);
    expect(cut(take("One."))).toEqual(["0 One."]);
  });

  it("follows a correction, and puts a repeated phrase in the right place", () => {
    const same = Array.from({ length: 6 }, () => "do it again please now").join(" ");
    const pauses = [5, 10, 15, 20, 25].map((word) => ({ word, at_ms: word * 1000 }));
    expect(cut(record(1, 1, same, { pauses }))).toEqual([0, 5, 10, 15, 20, 25].map((w) => `${w * 1000} do it again please now`));
    const long = histories.long()[0];
    const fixed = paragraphs({ ...long, fin: long.pasted.replace("queue_lease_test.go", "the queue lease test") });
    expect(fixed.map((p) => p.at_ms)).toEqual([0, 31_000, 64_000, 97_000]);
  });

  it("a row from before the times is one paragraph", () => {
    expect(cut(record(1, 1, "Old and plain."))).toEqual(["0 Old and plain."]);
  });
});

it("says pasted only when it was, and why not when it wasn't", () => {
  const says = (delivery: Take["delivery"]) => whatHappened(record(1, 1, "A text.", { delivery }));
  expect(says({ Pasted: { method: "FileSink" } })).toBeNull();
  expect(says({ Sent: { method: "VirtualKeyboard" } })?.says).toBe("Sent.");
  expect(says({ Copied: { reason: "clipboard-only mode" } })).toEqual({ says: "Copied, not pasted.", bad: false });
  const reason = "You had moved to another window.";
  expect(says({ NotPasted: { reason, press: "CtrlV", rest: false } })).toEqual({ says: "Copied, not pasted.", bad: false, why: reason });
  expect(says({ NotPasted: { reason, press: "CtrlV", rest: true } })?.says).toBe("Only the first part was pasted. The rest was copied.");
});

describe("search", () => {
  it("marks words by their start, without accents, inside names", () => {
    const hit = (text: string, q: string) => marks(text, q).filter((m) => m.hit).map((m) => m.text);
    expect(hit("The lease and the release", "lease")).toEqual(["lease"]);
    expect(hit("Café in queue_lease_test.go", "cafe LEA")).toEqual(["Café", "lease"]);
    expect(marks("ab cd", "").map((m) => m.text).join("")).toBe("ab cd");
  });

  it("does not end a sentence inside a file name", () => {
    const text = "First things first. Leave backoff.go alone. It works.";
    expect(excerpt(text, "alone")).toBe("… Leave backoff.go alone. …");
    expect(excerpt(text, "first")).toBe("First things first. …");
    expect(excerpt("Only this", "this")).toBe("Only this");
    expect(excerpt("第一句。第二句很长。", "第二句很长")).toBe("… 第二句很长。");
  });

  it("prefers the sentence with more of the words, and shortens an endless one", () => {
    expect(excerpt("The lease is old. The lease expiry is new.", "lease expiry")).toBe("… The lease expiry is new.");
    const endless = `${"and so on ".repeat(60)}needle ${"and so on ".repeat(60)}`;
    const got = excerpt(endless, "needle");
    expect(got).toMatch(/^… .*needle.* …$/);
    expect(got.length).toBeLessThan(270);
  });

  it("shows the start when only an older version of the text matched", () => {
    expect(excerpt("One thing. Another thing.", "zebra")).toBe("One thing. …");
  });
});

it("the fix key tries again only where the pill says so", () => {
  const of = (extra: Partial<Take>, text = "") => wantsRetry(record(1, 1, text, extra));
  expect(of({ outcome: { Failed: { error: "x" } } })).toBe(true);
  expect(of({ outcome: { Empty: { why: "MissedSpeech" } } })).toBe(true);
  expect(of({ outcome: { Failed: { error: "x" } }, has_audio: false })).toBe(false);
  expect(of({ outcome: { Failed: { error: "x" } } }, "It could not be pasted")).toBe(false);
  expect(of({ outcome: { Empty: { why: "DeadMic" } } })).toBe(false);
  expect(of({ outcome: "Cancelled" })).toBe(false);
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
