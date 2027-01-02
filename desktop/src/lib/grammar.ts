// Where grammar suggestions belong in text that may have been edited since they were made.
import type { ChangeDesc, Text } from "@codemirror/state";
import type { Suggestion } from "./ai";

/** As much source on each side as src-tauri/src/ai/grammar.rs sends along. */
const CONTEXT = 24;

/** Where `original` now starts: only if it is found with its surroundings exactly once. */
export function placeSuggestion(text: string, s: Pick<Suggestion, "before" | "original" | "after">): number | null {
  const passage = s.before + s.original + s.after;
  const at = text.indexOf(passage);
  if (at < 0 || text.indexOf(passage, at + 1) >= 0) return null;
  return at + s.before.length;
}

/** The suggestions of one file that still fit its text, where they now are. */
export function placeAll(text: string, suggestions: Suggestion[]): Suggestion[] {
  return suggestions.flatMap(s => {
    const from = placeSuggestion(text, s);
    return from === null ? [] : [{ ...s, from, to: from + s.original.length }];
  });
}

const letter = /[\p{L}\p{N}]/u;
const joined = (left: string, right: string) => letter.test(left.slice(-1)) && letter.test(right.slice(0, 1));

/**
 * A suggestion after an edit of its file: moved along with its words, or null if they were
 * changed or are now part of a longer word.
 */
export function follow(s: Suggestion, changes: ChangeDesc, doc: Text): Suggestion | null {
  let changed = false;
  changes.iterChangedRanges((from, to) => { changed ||= from < s.to && to > s.from; });
  if (changed) return null;
  const from = changes.mapPos(s.from, 1);
  const to = changes.mapPos(s.to, -1);
  if (doc.sliceString(from, to) !== s.original) return null;
  const before = doc.sliceString(Math.max(0, from - CONTEXT), from);
  const after = doc.sliceString(to, Math.min(doc.length, to + CONTEXT));
  const grew = (joined(before, s.original) && !joined(s.before, s.original))
    || (joined(s.original, after) && !joined(s.original, s.after));
  return grew ? null : { ...s, from, to, before, after };
}
