import { EditorState, type TransactionSpec } from "@codemirror/state";
import { expect, it } from "vitest";
import type { Suggestion } from "./ai";
import { placeAll, placeSuggestion } from "./grammar";
import { setSuggestions, suggestionField } from "./grammarMarks";

const source = "We know that the results shows a clear trend in the the data.\nThe end.";

function suggestion(id: number, original: string, replacement: string, text = source): Suggestion {
  const from = text.indexOf(original);
  const to = from + original.length;
  return {
    id, path: "main.tex", from, to, original, replacement, reason: "",
    before: text.slice(Math.max(0, from - 24), from), after: text.slice(to, to + 24),
  };
}
const shows = suggestion(0, "shows", "show");
const double = suggestion(1, "the the", "the");

/** The marks after some edits, as `text@position`. */
function after(...edits: TransactionSpec["changes"][]) {
  let state = EditorState.create({ doc: source, extensions: suggestionField });
  state = state.update({ effects: setSuggestions.of({ found: [shows, double], selected: null }) }).state;
  for (const changes of edits) state = state.update({ changes }).state;
  const { found } = state.field(suggestionField);
  // Whatever is still marked is always the words it is about.
  for (const s of found) expect(state.sliceDoc(s.from, s.to)).toBe(s.original);
  return { found, text: state.doc.toString() };
}
const ids = (found: Suggestion[]) => found.map(s => s.id);

it("places a suggestion that is unique with its surroundings, also after edits elsewhere", () => {
  expect(placeSuggestion(source, shows)).toBe(shows.from);
  expect(placeSuggestion("A new first line.\n" + source, shows)).toBe(shows.from + 18);
});

it("drops a suggestion whose text was edited or repeated", () => {
  expect(placeSuggestion(source.replace("shows", "show"), shows)).toBeNull();
  expect(placeSuggestion(source.replace("results", "findings"), shows)).toBeNull();
  expect(placeSuggestion(source + "\n" + source, shows)).toBeNull();
  expect(placeSuggestion("aaaa", { before: "", original: "aaa", after: "" })).toBeNull();
});

it("moves marks with edits around them, and can find them again in the saved text", () => {
  const { found, text } = after(
    { from: 0, insert: "First. " },
    { from: 7 + source.indexOf("results"), to: 7 + source.indexOf("results") + 7, insert: "findings" },
  );
  expect(ids(found)).toEqual([0, 1]);
  expect(placeAll(text, found)).toEqual(found);
});

it("drops a mark once its words change, grow or go", () => {
  expect(ids(after({ from: shows.from + 2, insert: "x" }).found)).toEqual([1]);
  expect(ids(after({ from: shows.to, insert: "y" }).found)).toEqual([1]);
  expect(ids(after({ from: shows.from - 1, to: shows.from }).found)).toEqual([1]);
  expect(ids(after({ from: shows.from, to: shows.to, insert: "shows" }).found)).toEqual([1]);
  expect(after({ from: 0, to: source.length }).found).toEqual([]);
  // A comma after the word leaves it as it was.
  expect(ids(after({ from: shows.to, insert: "," }).found)).toEqual([0, 1]);
});
