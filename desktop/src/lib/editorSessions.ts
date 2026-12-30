// Editor states per file, so undo history, folds and the reading position survive file switches.
import { isolateHistory } from "@codemirror/commands";
import { EditorState, StateEffect, Transaction, type Extension, type TransactionSpec } from "@codemirror/state";

export interface EditorSession {
  state: EditorState;
  scroll?: StateEffect<unknown>;
}

const LIMIT = 20;
let current: string | null = null;
let generation: number | null = null;
const saved = new Map<string, EditorSession>();

/** Line endings as CodeMirror stores them. */
export function normalizeNewlines(text: string) {
  return text.replace(/\r\n?/g, "\n");
}

/** Brings a saved state up to date with `text` without letting undo revert somebody else's change. */
export function resume(saved: EditorState, text: string, extensions: Extension[]): EditorState {
  const next = saved.update({ effects: StateEffect.reconfigure.of(extensions) }).state;
  const before = next.doc.toString();
  const after = normalizeNewlines(text);
  if (before === after) return next;
  const max = Math.min(before.length, after.length);
  let prefix = 0;
  while (prefix < max && before[prefix] === after[prefix]) prefix++;
  let suffix = 0;
  while (suffix < max - prefix && before[before.length - 1 - suffix] === after[after.length - 1 - suffix]) suffix++;
  return next.update({
    changes: { from: prefix, to: before.length - suffix, insert: after.slice(prefix, after.length - suffix) },
    annotations: Transaction.addToHistory.of(false),
  }).state;
}

/**
 * Puts away the `live` editor state and returns the one for `path`. The scroll position is
 * only returned if the text is as it was left.
 */
export function openSession(path: string, text: string, live: EditorSession, extensions: Extension[]): EditorSession {
  if (current !== null && current !== path) {
    saved.delete(current);
    saved.set(current, live);
  }
  const previous = current === path ? live : saved.get(path);
  saved.delete(path);
  while (saved.size > LIMIT) saved.delete(saved.keys().next().value!);
  current = path;
  if (!previous) return { state: EditorState.create({ doc: text, extensions }) };
  const state = resume(previous.state, text, extensions);
  return { state, scroll: state.doc === previous.state.doc ? previous.scroll : undefined };
}

/** Forgets everything when the project changes. `path` is the file a new editor starts with. */
export function useProject(next: number) {
  if (generation !== next) clearSessions();
  generation = next;
}

export function startSession(path: string | null) {
  current = path;
}

const within = (path: string, root: string) => path === root || path.startsWith(root + "/");

export function renameSession(from: string, to: string) {
  const remap = (path: string) => (within(path, from) ? to + path.slice(from.length) : path);
  const entries = [...saved];
  saved.clear();
  for (const [path, session] of entries) saved.set(remap(path), session);
  if (current !== null) current = remap(current);
}

export function dropSession(path: string) {
  for (const key of [...saved.keys()]) if (within(key, path)) saved.delete(key);
  if (current !== null && within(current, path)) current = null;
}

export function clearSessions() {
  saved.clear();
  current = null;
}

export interface CheckedChange {
  from: number;
  to: number;
  expected: string;
  insert: string;
}

/** One undo step applying every change, or null if any range no longer holds the expected text. */
export function checkedChanges(state: EditorState, changes: CheckedChange[]): TransactionSpec | null {
  const valid = changes.every(
    (c) => c.from >= 0 && c.from <= c.to && c.to <= state.doc.length && state.sliceDoc(c.from, c.to) === c.expected,
  );
  if (!valid) return null;
  return {
    changes: changes.map(({ from, to, insert }) => ({ from, to, insert })),
    annotations: isolateHistory.of("full"),
    userEvent: "input.replace",
  };
}
