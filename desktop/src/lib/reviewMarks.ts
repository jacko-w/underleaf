// The review in the text: comments, insertions and deletions, and the Comment button beside a
// selection. CodeEditor.vue matches them to the text and passes them in with showMarks().
import { Prec, StateEffect, StateField, type Extension } from "@codemirror/state";
import { foldedRanges, unfoldEffect } from "@codemirror/language";
import { Decoration, EditorView, WidgetType, keymap, showTooltip, type DecorationSet } from "@codemirror/view";
import type { Passage } from "./review";
import "./reviewMarks.css";

class Deletion extends WidgetType {
  constructor(readonly key: string, readonly selected: boolean) { super(); }
  eq(other: Deletion) { return other.key === this.key && other.selected === this.selected; }
  toDOM() {
    const mark = document.createElement("span");
    mark.className = this.selected ? "review-deletion selected" : "review-deletion";
    mark.dataset.review = this.key;
    mark.title = "Deletion";
    return mark;
  }
  ignoreEvent() { return false; }
}

interface Marks { passages: Passage[]; selected: string; rest: DecorationSet; chosen: DecorationSet }

const classes = { comment: "commented", insert: "review-insertion" };
function draw(passages: Passage[], selected: string): Marks {
  const of = (chosen: boolean) => Decoration.set(passages.filter(p => (p.key === selected) === chosen).map(p =>
    p.kind === "delete"
      ? Decoration.widget({ widget: new Deletion(p.key, chosen), side: -1 }).range(p.from)
      : Decoration.mark({ class: classes[p.kind] + (chosen ? " selected" : ""), attributes: { "data-review": p.key } }).range(p.from, p.to)), true);
  return { passages, selected, rest: of(false), chosen: of(true) };
}

const setMarks = StateEffect.define<{ passages: Passage[]; selected: string }>();
const marks = StateField.define<Marks>({
  create: () => draw([], ""),
  update(value, tr) {
    for (const effect of tr.effects) if (effect.is(setMarks)) return draw(effect.value.passages, effect.value.selected);
    if (!tr.docChanged || !value.passages.length) return value;
    // They move with the text while someone types, until they are matched to it again.
    return draw(value.passages.flatMap(p => {
      const from = tr.changes.mapPos(p.from, 1);
      const to = p.kind === "delete" ? from : tr.changes.mapPos(p.to, -1);
      return p.kind === "delete" || to > from ? [{ ...p, from, to }] : [];
    }), value.selected);
  },
  // The selected one is innermost, so it shows through any it overlaps.
  provide: field => [
    EditorView.decorations.from(field, value => value.rest),
    Prec.high(EditorView.decorations.from(field, value => value.chosen)),
  ],
});

export function showMarks(view: EditorView, passages: Passage[], selected: string) {
  view.dispatch({ effects: setMarks.of({ passages, selected }) });
}

/** The marks that touch a stretch of the text. */
export const marksOn = (view: EditorView, from: number, to: number) =>
  view.state.field(marks).passages.filter(p => p.from < to && p.to > from || p.from === p.to && p.from >= from && p.to <= to);

/** Scrolls the selected passage into view, and opens a fold that hides it. */
export function revealMark(view: EditorView) {
  const { passages, selected } = view.state.field(marks);
  const passage = passages.find(p => p.key === selected);
  if (!passage) return;
  const unfold: StateEffect<unknown>[] = [];
  foldedRanges(view.state).between(passage.from, passage.to, (from, to) => { unfold.push(unfoldEffect.of({ from, to })); });
  view.dispatch({ effects: [...unfold, EditorView.scrollIntoView(passage.from, { y: "nearest", yMargin: 90 })] });
}

/** `open` gets every mark at the caret or under the pointer, always in the same order. */
export function reviewMarks(open: (keys: string[]) => boolean): Extension {
  return [
    marks,
    keymap.of([{ key: "Alt-Enter", run: ({ state }) => {
      const at = state.selection.main.head;
      return open(state.field(marks).passages.filter(p => p.from <= at && p.to >= at).map(p => p.key));
    } }]),
    EditorView.domEventHandlers({
      click(event, view) {
        if (!view.state.selection.main.empty) return false;
        const under = new Set(event.composedPath().flatMap(el => el instanceof HTMLElement && el.dataset.review ? [el.dataset.review] : []));
        return open(view.state.field(marks).passages.map(p => p.key).filter(key => under.has(key)));
      },
    }),
  ];
}

export function commentButton(run: () => void): Extension {
  return showTooltip.compute(["selection"], state => {
    const range = state.selection.main;
    if (range.empty || state.selection.ranges.length > 1 || !state.sliceDoc(range.from, range.to).trim()) return null;
    return {
      pos: range.head,
      above: true,
      create() {
        const dom = document.createElement("button");
        dom.type = "button";
        dom.className = "comment-selection";
        const icon = dom.appendChild(document.createElement("span"));
        icon.className = "material-symbols-outlined";
        icon.textContent = "add_comment";
        icon.ariaHidden = "true";
        dom.append("Comment");
        dom.onmousedown = event => event.preventDefault();
        dom.onclick = run;
        return { dom };
      },
    };
  });
}
