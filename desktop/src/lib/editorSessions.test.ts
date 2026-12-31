import { history, undo } from "@codemirror/commands";
import { EditorState, type Transaction } from "@codemirror/state";
import { beforeEach, expect, it } from "vitest";
import { checkedChanges, clearSessions, dropSession, openSession, renameSession } from "./editorSessions";

const extensions = () => [history()];
const empty = () => ({ state: EditorState.create() });

function undone(state: EditorState) {
  let next = state;
  undo({ state, dispatch: (tr: Transaction) => (next = tr.state) });
  return next.doc.toString();
}

const type = (state: EditorState, from: number, insert: string) => state.update({ changes: { from, insert } }).state;

beforeEach(clearSessions);

it("keeps undo history across a file switch", () => {
  const a = type(openSession("a.tex", "one\ntwo", empty(), extensions()).state, 0, "my ");
  const b = openSession("b.tex", "other", { state: a }, extensions()).state;
  expect(undone(b)).toBe("other");
  const back = openSession("a.tex", "my one\r\ntwo", { state: b }, extensions()).state;
  expect(undone(back)).toBe("one\ntwo");
});

it("never undoes a change made elsewhere", () => {
  const a = type(openSession("a.tex", "first\nsecond", empty(), extensions()).state, 0, "mine ");
  openSession("b.tex", "", { state: a }, extensions());
  const back = openSession("a.tex", "mine first\nsecond theirs", empty(), extensions()).state;
  expect(undone(back)).toBe("first\nsecond theirs");
});

it("follows renames of files and folders and forgets deleted ones", () => {
  const a = type(openSession("one/a.tex", "text", empty(), extensions()).state, 0, "my ");
  openSession("b.tex", "", { state: a }, extensions());
  renameSession("one", "two");
  const back = openSession("two/a.tex", "my text", empty(), extensions()).state;
  expect(undone(back)).toBe("text");
  openSession("b.tex", "", { state: back }, extensions());
  dropSession("two");
  expect(undone(openSession("two/a.tex", "my text", empty(), extensions()).state)).toBe("my text");
});

it("applies checked changes together or not at all", () => {
  const state = EditorState.create({ doc: "aa bb", extensions: extensions() });
  const good = { from: 0, to: 2, expected: "aa", insert: "x" };
  expect(checkedChanges(state, [good, { from: 3, to: 5, expected: "cc", insert: "y" }])).toBeNull();
  const next = state.update(checkedChanges(state, [good, { from: 3, to: 5, expected: "bb", insert: "y" }])!).state;
  expect(next.doc.toString()).toBe("x y");
  expect(undone(next)).toBe("aa bb");
});
