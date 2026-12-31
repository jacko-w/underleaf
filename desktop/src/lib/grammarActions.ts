// Jumping to, applying and dropping grammar suggestions, for the dialog and the editor.
import type { Suggestion } from "./ai";
import { afterAccept, placeSuggestion } from "./grammar";
import { lineColumn } from "./references";
import { editorBridge, gotoLocation, notify, openFile, session, state } from "./store";

export function dismissSuggestion(id: number) {
  if (!state.grammar) return;
  state.grammar.suggestions = state.grammar.suggestions.filter(s => s.id !== id);
}

/** Opens the suggestion's file and finds it there; drops it if that text has changed. */
async function locate(s: Suggestion) {
  const generation = session.generation;
  if (state.openPath !== s.path) await openFile(s.path);
  const text = generation === session.generation && state.openPath === s.path ? editorBridge.getContent?.() : null;
  if (text == null) return null;
  const from = placeSuggestion(text, s);
  if (from === null) {
    dismissSuggestion(s.id);
    notify("That text has changed, so the suggestion was dropped.");
    return null;
  }
  return { from, text };
}

export async function jumpToSuggestion(s: Suggestion) {
  const found = await locate(s);
  if (!found) return;
  if (state.ui.layout === "pdf") state.ui.layout = "split";
  const { line, column } = lineColumn(found.text, found.from);
  await gotoLocation(s.path, line, column);
}

/** Applies one correction as one undo step. */
export async function acceptSuggestion(s: Suggestion) {
  const found = await locate(s);
  if (!found || !state.grammar?.suggestions.some(other => other.id === s.id)) return;
  const { from, text } = found;
  const rest = afterAccept(text, s, state.grammar.suggestions);
  const change = { from, to: from + s.original.length, expected: s.original, insert: s.replacement };
  if (editorBridge.applyChanges?.([change])) state.grammar.suggestions = rest;
}
