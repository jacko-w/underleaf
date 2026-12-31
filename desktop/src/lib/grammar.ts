// Where grammar suggestions belong in text that may have been edited since they were made.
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

/**
 * The other suggestions once `accepted` has been applied to `text`. Those nearby get the new
 * surroundings, so that accepting one of two corrections in a sentence keeps the other.
 */
export function afterAccept(text: string, accepted: Suggestion, suggestions: Suggestion[]): Suggestion[] {
  const rest = suggestions.filter(s => s.id !== accepted.id);
  const at = placeSuggestion(text, accepted);
  if (at === null) return rest;
  const end = at + accepted.original.length;
  const next = text.slice(0, at) + accepted.replacement + text.slice(end);
  return rest.map(s => {
    const found = s.path === accepted.path ? placeSuggestion(text, s) : null;
    if (found === null) return s;
    const from = found >= end ? found + accepted.replacement.length - accepted.original.length : found;
    const to = from + s.original.length;
    return { ...s, from, to, before: next.slice(Math.max(0, from - CONTEXT), from), after: next.slice(to, to + CONTEXT) };
  });
}
