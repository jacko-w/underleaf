// Insert-menu templates: CodeMirror snippets whose first empty field wraps the selection.
import { snippet } from "@codemirror/autocomplete";
import type { EditorState, Transaction } from "@codemirror/state";

/** Stands in for the selection while the template is parsed (private use area, never typed). */
const PLACEHOLDER = "\uE000";

/**
 * Inserts `template`, putting the selected text in its first `#{}`. The text is swapped in after
 * parsing: snippet syntax has no way to escape `${…}` or `#{…}`, both common in LaTeX.
 */
export function insertTemplate(target: { state: EditorState; dispatch: (tr: Transaction) => void }, template: string) {
  const { state } = target;
  const { from, to } = state.selection.main;
  const selected = state.doc.slice(from, to);
  if (!selected.length || !template.includes("#{}")) {
    snippet(template)(target, { label: "" }, from, to);
    return;
  }
  let inserted!: Transaction;
  snippet(template.replace("#{}", `#{${PLACEHOLDER}}`))(
    { state, dispatch: (tr) => { inserted = tr; } },
    { label: "" }, from, to,
  );
  const at = from + inserted.newDoc.sliceString(from).indexOf(PLACEHOLDER);
  // One transaction, so a single undo restores the original text.
  target.dispatch(state.update(
    { changes: inserted.changes, selection: inserted.selection, effects: inserted.effects, scrollIntoView: true, userEvent: "input.complete" },
    { changes: { from: at, to: at + PLACEHOLDER.length, insert: selected }, sequential: true },
  ));
}
