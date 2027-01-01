// Grammar suggestions in the text. Once placed they are followed through every edit, so the editor
// knows best where those of the open file are, and tells lib/grammarActions.ts.
import { foldedRanges, unfoldEffect } from "@codemirror/language";
import { Prec, StateEffect, StateField, type EditorState, type Extension } from "@codemirror/state";
import { Decoration, EditorView, keymap, type DecorationSet } from "@codemirror/view";
import type { Suggestion } from "./ai";
import { follow } from "./grammar";
import "./grammarMarks.css";

interface Marks { found: Suggestion[]; selected: number | null; drawn: DecorationSet }

const draw = (found: Suggestion[], selected: number | null): Marks => ({
  found, selected,
  drawn: Decoration.set(found.map(s => Decoration.mark({
    class: s.id === selected ? "grammar-issue selected" : "grammar-issue",
    attributes: { "data-grammar": String(s.id) },
  }).range(s.from, s.to)), true),
});

export const setSuggestions = StateEffect.define<{ found: Suggestion[]; selected: number | null }>();
export const suggestionField = StateField.define<Marks>({
  create: () => draw([], null),
  update(value, tr) {
    for (const effect of tr.effects) if (effect.is(setSuggestions)) return draw(effect.value.found, effect.value.selected);
    if (!tr.docChanged || !value.found.length) return value;
    return draw(value.found.flatMap(s => follow(s, tr.changes, tr.newDoc) ?? []), value.selected);
  },
  // Innermost, so they show on top of a comment's highlight.
  provide: field => Prec.high(EditorView.decorations.from(field, value => value.drawn)),
});

const at = (state: EditorState, id: number) => state.field(suggestionField).found.find(s => s.id === id);

/** Scrolls the suggestion into view, and opens a fold that hides it. */
export function revealSuggestion(view: EditorView, id: number): boolean {
  const s = at(view.state, id);
  if (!s) return false;
  const unfold: StateEffect<unknown>[] = [];
  foldedRanges(view.state).between(s.from, s.to, (from, to) => { unfold.push(unfoldEffect.of({ from, to })); });
  view.dispatch({ effects: [...unfold, EditorView.scrollIntoView(s.from, { y: "nearest", yMargin: 90 })] });
  return true;
}

/** Where its first line is drawn, while that is in sight. */
export function suggestionBox(view: EditorView, id: number): DOMRect | null {
  const box = view.contentDOM.querySelector(`[data-grammar="${id}"]`)?.getClientRects()[0];
  const page = view.scrollDOM.getBoundingClientRect();
  return box && box.bottom > page.top && box.top < page.bottom ? box : null;
}

/** `open` gets the suggestion that was clicked, or that ⌥Enter finds at the caret. */
export function grammarMarks(open: (id: number) => void, moved: (found: Suggestion[]) => void): Extension {
  return [
    suggestionField,
    keymap.of([{ key: "Alt-Enter", run: ({ state }) => {
      const caret = state.selection.main.head;
      const found = state.field(suggestionField).found.find(s => s.from <= caret && s.to >= caret);
      if (found) open(found.id);
      return !!found;
    } }]),
    EditorView.domEventHandlers({
      click(event, view) {
        if (!view.state.selection.main.empty) return false;
        const mark = event.composedPath().find((el): el is HTMLElement => el instanceof HTMLElement && !!el.dataset.grammar);
        const found = mark && at(view.state, Number(mark.dataset.grammar));
        if (found) open(found.id);
        return !!found;
      },
    }),
    EditorView.updateListener.of(update => {
      if (update.docChanged) moved(update.state.field(suggestionField).found);
    }),
  ];
}
