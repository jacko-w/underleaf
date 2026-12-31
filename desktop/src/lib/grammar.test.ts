import { expect, it } from "vitest";
import type { Suggestion } from "./ai";
import { afterAccept, placeSuggestion } from "./grammar";

const source = "We know that the results shows a clear trend in the the data.\nThe end.";

function suggestion(id: number, original: string, replacement: string, text = source): Suggestion {
  const from = text.indexOf(original);
  const to = from + original.length;
  return {
    id, path: "main.tex", from, to, original, replacement, reason: "",
    before: text.slice(Math.max(0, from - 24), from), after: text.slice(to, to + 24),
  };
}

it("places a suggestion that is unique with its surroundings, also after edits elsewhere", () => {
  const s = suggestion(0, "shows", "show");
  expect(placeSuggestion(source, s)).toBe(s.from);
  expect(placeSuggestion("A new first line.\n" + source, s)).toBe(s.from + 18);
});

it("drops a suggestion whose text was edited or repeated", () => {
  const s = suggestion(0, "shows", "show");
  expect(placeSuggestion(source.replace("shows", "show"), s)).toBeNull();
  expect(placeSuggestion(source.replace("results", "findings"), s)).toBeNull();
  expect(placeSuggestion(source + "\n" + source, s)).toBeNull();
  expect(placeSuggestion("aaaa", { before: "", original: "aaa", after: "" })).toBeNull();
});

it("keeps a neighbouring suggestion usable after one is accepted", () => {
  const first = suggestion(0, "shows", "show");
  const second = suggestion(1, "the the", "the");
  const elsewhere = { ...suggestion(2, "end", "End"), path: "other.tex" };
  const next = source.replace("shows", "show");
  const [moved, untouched] = afterAccept(source, first, [first, second, elsewhere]);
  expect(placeSuggestion(next, moved)).toBe(next.indexOf("the the"));
  expect(untouched).toBe(elsewhere);

  const [earlier] = afterAccept(source, second, [first, second]);
  expect(placeSuggestion(source.replace("the the", "the"), earlier)).toBe(first.from);
});
