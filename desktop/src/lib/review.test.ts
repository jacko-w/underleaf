import { describe, expect, it } from "vitest";
import { age, authorHue, authorName, diagnostic, draftKey, initials, newComments, placeDraft, reviewKey, shortTime, reviewPassages, reviewTarget } from "./review";
import type { CommentThread, TrackedChange } from "./overleaf";

const location = {
  docId: "doc",
  path: "chapter.tex",
  position: 10,
  line: 2,
  column: 5,
  context: { startLine: 1, endLine: 3, before: ["Intro"], line: "The sky is blue.", after: ["End"] },
};
const thread: CommentThread = {
  ...location,
  threadId: "thread",
  selectedText: "sky",
  resolved: false,
  messages: [],
};
const change: TrackedChange = {
  ...location,
  id: "change",
  kind: "insert",
  text: "sky",
  author: { name: "Sam", first_name: null, last_name: null },
};

describe("review navigation", () => {
  it("uses one-based coordinates for comments and insertions", () => {
    for (const item of [thread, change]) {
      expect(reviewTarget(item, "Intro\nThe sky is blue.")).toEqual({ line: 2, column: 5, length: 3 });
    }
  });

  it("finds a unique shifted line and normalises multiline selections", () => {
    const item = { ...thread, selectedText: "sky is blue.\r\nEnd" };
    expect(reviewTarget(item, "Title\nIntro\nThe sky is blue.\nEnd")).toEqual({ line: 3, column: 5, length: 16 });
  });

  it("does not guess when local edits remove or duplicate the passage", () => {
    expect(reviewTarget(thread, "Intro\nThe sea is blue.")).toBeNull();
    expect(reviewTarget(thread, "The sky is blue.\nIntro\nThe sky is blue.")).toBeNull();
    expect(reviewTarget({ ...thread, selectedText: "" }, "Intro\nThe sky is blue.")).toBeNull();
    expect(reviewTarget({ ...thread, context: null, column: 1 }, "Intro\nThe sky is blue.")).toBeNull();
  });

  it("requires an unambiguous line for cached review even at the old coordinates", () => {
    expect(reviewTarget(thread, "Intro\nThe sky is blue.\nThe sky is blue.", true)).toBeNull();
    expect(reviewTarget(thread, "Title\nIntro\nThe sky is blue.", true)?.line).toBe(3);
  });

  it("places the cursor at a verified deletion point without selecting nearby words", () => {
    const deletion = { ...change, kind: "delete" as const, text: "bright " };
    expect(reviewTarget(deletion, "Intro\nThe sky is blue.")).toEqual({ line: 2, column: 5, length: 0 });
    expect(reviewTarget({ ...deletion, context: null }, "Intro\nThe sky is blue.")).toBeNull();
  });
});

it("handles partial and missing author names", () => {
  expect(authorName({ first_name: "Sam", last_name: null, name: null })).toBe("Sam");
  expect(authorName(null)).toBe("Reviewer");
});

it("only copies the known diagnostic fields", () => {
  const error = { kind: "invalidResponse" as const, version: "1.3.0", command: "comments list", code: 0, line: 1, column: 2, stdout: "private" };
  expect(diagnostic(error)).toBe("olcli 1.3.0\nCommand: olcli comments list\nExit code: 0\nInvalid response at line 1, column 2");
});

it("keeps overlapping threads and tracked insertions independently addressable", () => {
  const source = "Intro\nThe sky is blue.";
  const insertion = { ...change, id: thread.threadId };
  expect(reviewTarget(insertion, source, true)).toEqual(reviewTarget(thread, source));
  expect(reviewKey(insertion)).not.toBe(reviewKey(thread));
  const deletion = { ...change, id: "removed", kind: "delete" as const, text: "bright " };
  const items = [thread, insertion, deletion, { ...thread, path: "other.tex" }];
  expect(reviewPassages(items, thread.path, source, true)).toEqual([
    { key: "thread:thread", kind: "comment", from: 10, to: 13 },
    { key: "change:thread", kind: "insert", from: 10, to: 13 },
    { key: "change:removed", kind: "delete", from: 10, to: 10 },
  ]);
});

it("leaves ambiguous live and cached deletion points unplaced", () => {
  const deletion = { ...change, kind: "delete" as const, text: "bright " };
  for (const cached of [false, true]) {
    expect(reviewTarget(deletion, "Intro\nThe sky is blue.\nThe sky is blue.", cached)).toBeNull();
    expect(reviewTarget(deletion, "Title\nIntro\nThe sky is blue.", cached)).toEqual({ line: 3, column: 5, length: 0 });
  }
});

it("scopes unsent drafts to the linked project and exact target", () => {
  const reply = { kind: "reply" as const, id: "thread", body: "" };
  expect(draftKey("one", reply)).not.toBe(draftKey("two", reply));
  expect(draftKey("one", reply)).toBe(draftKey("one", { ...reply, body: "draft" }));
  const add = { kind: "add" as const, path: "test.tex", position: 2, text: "sky", body: "" };
  expect(draftKey("one", add)).not.toBe(draftKey("one", { ...add, text: "sea" }));
});

it("restores new comments from their saved keys, for this project only", () => {
  const add = { kind: "add" as const, path: "test.tex", position: 2, text: "sky", body: "" };
  const mine = draftKey("one", add);
  const early = draftKey("", add);
  const keys = [mine, early, draftKey("two", add), draftKey("one", { kind: "reply", id: "thread", body: "" }), "damaged"];
  expect(newComments(keys, "one").map(draft => draft.key)).toEqual([mine, early]);
  expect(newComments([mine], "one")[0]).toMatchObject({ path: "test.tex", position: 2, text: "sky" });
});

it("moves a new comment only to an unambiguous passage", () => {
  const draft = { position: 4, text: "sky" };
  expect(placeDraft(draft, "The sky, the sky")).toBe(4);
  expect(placeDraft(draft, "Now the sky")).toBe(8);
  expect(placeDraft(draft, "Now the sky and sky")).toBeNull();
  expect(placeDraft(draft, "Now the sea")).toBeNull();
});

it("describes people and times", () => {
  expect(initials("Alexandria van Moss")).toBe("AV");
  expect(authorHue("Mira Chen")).toBe(authorHue("Mira Chen"));
  const now = new Date(2026, 5, 12, 20, 0).getTime();
  expect(shortTime(null, now)).toBe("");
  expect(shortTime(String(now), now)).toBe(shortTime(new Date(now).toISOString(), now));
  expect(shortTime(new Date(2025, 5, 12).getTime(), now)).toContain("2025");
  expect([30_000, 5 * 60_000, 3 * 3_600_000, 50 * 3_600_000].map(ms => age(now - ms, now)))
    .toEqual(["just now", "5 min ago", "3 h ago", "2 days ago"]);
});
