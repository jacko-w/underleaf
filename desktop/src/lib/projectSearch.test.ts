import { expect, it } from "vitest";
import { findMatches, replaceMatches, searchable } from "./projectSearch";

const options = { matchCase: false, wholeWord: false };

it("searches literally, with case and whole-word options", () => {
  const text = "Été a.b\nété étés aXb";
  expect(findMatches(text, "été", options).map((m) => m.line)).toEqual([1, 2, 2]);
  expect(findMatches(text, "été", { ...options, matchCase: true })).toHaveLength(2);
  expect(findMatches(text, "été", { ...options, wholeWord: true })).toHaveLength(2);
  expect(findMatches(text, "a.b", options)).toHaveLength(1);
});

it("reports UTF-16 offsets and inserts replacements as typed", () => {
  const text = "😀 cat\r\ncat";
  const matches = findMatches(text, "cat", options);
  expect(matches.map((m) => [m.from, m.line, m.column])).toEqual([[3, 1, 4], [8, 2, 1]]);
  expect(matches[0].preview).toBe("😀 cat");
  expect(replaceMatches(text, matches, "$& $1")).toBe("😀 $& $1\r\n$& $1");
});

it("skips folders that are not backed up", () => {
  expect(["a.tex", "x/notes.md"].every(searchable)).toBe(true);
  expect(["build/a.tex", ".texcraft/a.txt", "a.png"].some(searchable)).toBe(false);
});
