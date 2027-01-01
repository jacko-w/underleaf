import { history, undo } from "@codemirror/commands";
import { EditorState, type TransactionSpec } from "@codemirror/state";
import { beforeEach, expect, it, vi } from "vitest";
import type { Prepared, Suggestion } from "./ai";
import type { Choice } from "./providers";

const api = vi.hoisted(() => ({
  prepareGrammar: vi.fn(), sendGrammar: vi.fn(), cancelGrammar: vi.fn(), cancel: vi.fn(),
}));
vi.mock("./ai", () => ({ ai: api }));
vi.mock("./files", async original => ({ ...await original<object>(), flushSave: async () => {} }));

import { checkedChanges } from "./editorSessions";
import {
  acceptSuggestion, cardOpen, check, dismissSuggestion, grammar, prose, resetGrammar, showSuggestion, stepSuggestion, stopCheck, suggestionsMoved,
} from "./grammarActions";
import { setSuggestions, suggestionField } from "./grammarMarks";
import { closePopover } from "./overlay";
import { editorBridge, session, state } from "./state";

const claude: Choice = { provider: "claude", model: "sonnet", effort: null };
const codex: Choice = { provider: "codex", model: "gpt", effort: null };
const source = "The results shows a trend in the the data.";
const input = JSON.stringify([{ id: 0, text: "The results shows a trend." }, { id: 1, text: "See ▢." }]);
const request = (changes: Partial<Prepared> = {}): Prepared =>
  ({ id: "1", choice: claude, instructions: "", input, estimatedTokens: 1, withheld: 0, ...changes });

function suggestion(original: string, replacement: string, path = "main.tex"): Suggestion {
  const from = source.indexOf(original);
  const to = from + original.length;
  return { id: 0, path, from, to, original, replacement, reason: "", before: source.slice(0, from), after: source.slice(to, to + 24) };
}
const answer = (...suggestions: Suggestion[]) => ({ suggestions, discarded: 0, inputTokens: 1, outputTokens: 1, model: "m" });

/** An answer that comes when the test says so. */
function later() {
  let resolve!: (value: unknown) => void, reject!: (error: unknown) => void;
  api.sendGrammar.mockReturnValue(new Promise((yes, no) => { resolve = yes; reject = no; }));
  return { resolve, reject };
}
const settle = () => new Promise(resolve => setTimeout(resolve));

let editor: EditorState;
/** The editor's side of it, without a view. */
function edit(spec: TransactionSpec) {
  editor = editor.update(spec).state;
  suggestionsMoved("main.tex", editor.field(suggestionField).found);
}

beforeEach(() => {
  vi.resetAllMocks();
  closePopover();
  resetGrammar();
  editor = EditorState.create({ doc: source, extensions: [suggestionField, history()] });
  Object.assign(state, { openPath: "main.tex", openKind: "text", saveState: "saved", conflict: null, texts: {} });
  Object.assign(editorBridge, {
    getContent: () => editor.doc.toString(),
    suggestionBox: () => ({ left: 0, top: 0, right: 10, bottom: 10 }),
    applyChanges: (changes: Parameters<typeof checkedChanges>[1]) => {
      const spec = checkedChanges(editor, changes);
      if (spec) edit(spec);
      return !!spec;
    },
  });
  api.prepareGrammar.mockResolvedValue(request({ id: "2" }));
});

async function checked(...suggestions: Suggestion[]) {
  api.sendGrammar.mockResolvedValue(answer(...suggestions));
  expect(await check(request(), ["a"], claude)).toBeNull();
  await settle();
  editor = editor.update({ effects: setSuggestions.of({ found: grammar.suggestions.filter(s => s.path === "main.tex"), selected: null }) }).state;
}

it("sends the chosen sections to the recipient that was shown, once", async () => {
  await checked();
  expect(api.prepareGrammar).toHaveBeenCalledExactlyOnceWith(["a"], claude);
  expect(api.sendGrammar).toHaveBeenCalledExactlyOnceWith("2", claude);
  expect(grammar.outcome).toBe("No issues");
  expect(prose(request())).toEqual(["The results shows a trend.", "See ▢."]);
});

it("sends nothing if the text, what is withheld or the recipient is no longer what was shown", async () => {
  for (const now of [{ input: "[]" }, { withheld: 1 }]) {
    api.prepareGrammar.mockResolvedValue(request(now));
    expect(await check(request(), ["a"], claude)).toMatchObject(now);
  }
  api.prepareGrammar.mockResolvedValue(request({ choice: codex }));
  expect(await check(request(), ["a"], codex)).toMatchObject({ choice: codex });
  expect(api.sendGrammar).not.toHaveBeenCalled();
  expect(grammar.running).toBe(false);
});

it("sends nothing while changes can't be saved", async () => {
  state.saveState = "error";
  await expect(check(request(), ["a"], claude)).rejects.toThrow("Save your changes first.");
  expect(api.prepareGrammar).not.toHaveBeenCalled();
});

it("stops, and ignores an answer that comes anyway", async () => {
  const reply = later();
  await check(request(), ["a"], claude);
  expect(grammar.running).toBe(true);
  stopCheck();
  expect(api.cancelGrammar).toHaveBeenCalledOnce();
  reply.resolve(answer(suggestion("shows", "show")));
  await settle();
  expect(grammar).toMatchObject({ running: false, stopping: false, suggestions: [], error: "", outcome: "" });
});

it("drops an answer for a project that has closed, and keeps an error to act on", async () => {
  const first = later();
  await check(request(), ["a"], claude);
  session.generation++;
  resetGrammar();
  const second = later();
  await check(request(), ["a"], claude);
  first.resolve(answer(suggestion("shows", "show")));
  await settle();
  expect(grammar).toMatchObject({ running: true, suggestions: [] });
  second.reject("Sign in first.");
  await settle();
  expect(grammar).toMatchObject({ running: false, error: "Sign in first." });
});

it("keeps only what still fits a text edited meanwhile, and opens nothing by itself", async () => {
  const reply = later();
  await check(request(), ["a"], claude);
  edit({ changes: { from: 4, to: 11, insert: "findings" } });
  reply.resolve(answer(suggestion("shows", "show"), { ...suggestion("the the", "the"), before: " trend in " }));
  await settle();
  expect(grammar.suggestions.map(s => s.original)).toEqual(["the the"]);
  expect(editor.sliceDoc(grammar.suggestions[0].from, grammar.suggestions[0].to)).toBe("the the");
  expect(cardOpen()).toBe(false);
});

it("accepts one as a single undo step and goes on to the next", async () => {
  await checked(suggestion("the the", "the"), suggestion("shows", "show"));
  expect(grammar.suggestions.map(s => s.original)).toEqual(["shows", "the the"]);
  await stepSuggestion(1);
  expect(cardOpen()).toBe(true);
  const [first, second] = grammar.suggestions.map(s => s.id);
  expect(grammar.selected).toBe(first);

  acceptSuggestion(first);
  expect(editor.doc.toString()).toBe("The results show a trend in the the data.");
  expect(grammar.selected).toBe(second);
  acceptSuggestion(second);
  expect(editor.doc.toString()).toBe("The results show a trend in the data.");
  expect([grammar.suggestions.length, cardOpen()]).toEqual([0, false]);

  undo({ state: editor, dispatch: tr => { editor = tr.state; } });
  expect(editor.doc.toString()).toBe("The results show a trend in the the data.");
  undo({ state: editor, dispatch: tr => { editor = tr.state; } });
  expect(editor.doc.toString()).toBe(source);
});

it("never opens another file by itself", async () => {
  const elsewhere = suggestion("shows", "show", "other.tex");
  await checked(suggestion("shows", "show"), elsewhere);
  await showSuggestion(grammar.suggestions[0].id);
  dismissSuggestion(grammar.suggestions[0].id);
  expect(grammar.suggestions.map(s => s.path)).toEqual(["other.tex"]);
  expect([state.openPath, cardOpen()]).toEqual(["main.tex", false]);
});
