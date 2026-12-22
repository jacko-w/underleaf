import { EditorState } from "@codemirror/state";
import { expect, it } from "vitest";
import { visual } from "./visual";

it("keeps prose editable and reveals an equation at the cursor without rewriting source", () => {
  const doc = "A \\textbf{short} note with $x^2$.";
  const start = EditorState.create({ doc, extensions: [visual] });
  expect(start.field(visual).size).toBe(4);
  const edit = start.update({ selection: { anchor: doc.indexOf("x^2") } });
  expect(edit.state.field(visual).size).toBe(3);
  expect(edit.docChanged).toBe(false);
  expect(edit.state.doc.toString()).toBe(doc);

  const from = doc.indexOf("short");
  const changed = edit.state.update({ changes: { from, to: from + 5, insert: "longer" } });
  expect(changed.state.doc.toString()).toBe(doc.replace("short", "longer"));

  // Moving the cursor within plain prose reuses the existing DecorationSet without rebuilding.
  const proseMove = start.update({ selection: { anchor: 1 } });
  expect(proseMove.state.field(visual)).toBe(start.field(visual));
});

it("leaves commented, literal and incomplete TeX alone", () => {
  const doc = "% \\section{Example}\n\\begin{verbatim}\n$x$\n\\end{verbatim}\n\\textbf{incomplete";
  expect(EditorState.create({ doc, extensions: [visual] }).field(visual).size).toBe(0);
});
