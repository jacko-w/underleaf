import { history, undo } from "@codemirror/commands";
import { nextSnippetField } from "@codemirror/autocomplete";
import { EditorState, type Transaction } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { insertTemplate } from "./snippets";

function editor(doc: string, anchor = 0, head = doc.length) {
  const target = {
    state: EditorState.create({ doc, selection: { anchor, head }, extensions: history() }),
    dispatch(tr: Transaction) { target.state = tr.state; },
  };
  return target;
}
const selection = (state: EditorState) => state.sliceDoc(state.selection.main.from, state.selection.main.to);

describe("insertTemplate", () => {
  it.each(["x ${y}^2$", "#{1} and ${name}", "\\{a\\} {b}", "two\n  lines ${z}"])("keeps %j intact", (text) => {
    const e = editor(text);
    insertTemplate(e, "\\section{#{}}\n");
    expect(e.state.doc.toString()).toBe(`\\section{${text}}\n`);
    expect(selection(e.state)).toBe(text);
    undo(e);
    expect(e.state.doc.toString()).toBe(text);
  });

  it("wraps into the first empty field and still steps through the others", () => {
    const e = editor("see ${n}$ here", 4, 9);
    insertTemplate(e, "\\href{#{https://}}{#{}}");
    expect(e.state.doc.toString()).toBe("see \\href{https://}{${n}$} here");
    expect(selection(e.state)).toBe("https://");
    nextSnippetField(e);
    expect(selection(e.state)).toBe("${n}$");
  });

  it("inserts a plain template without a selection", () => {
    const e = editor("ab", 1, 1);
    insertTemplate(e, "\\ref{#{}}");
    expect(e.state.doc.toString()).toBe("a\\ref{}b");
    expect(e.state.selection.main.head).toBe(6);
  });
});
