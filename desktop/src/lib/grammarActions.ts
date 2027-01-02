// The grammar check: one request, and the suggestions it left in the text. Only check() sends
// anything, and only what the author was shown. Accepting changes the local file, never Overleaf.
import { h, nextTick, reactive } from "vue";
import SuggestionCard from "../components/SuggestionCard.vue";
import { ai, type Prepared, type Suggestion } from "./ai";
import { place, showSource } from "./desk";
import { flushSave, openFile } from "./files";
import { placeAll } from "./grammar";
import { errorMessage } from "./ipc";
import { closePopover, openPopover, popover, type Anchor } from "./overlay";
import { sameChoice, type Choice } from "./providers";
import { editorBridge, findNode, notify, session, state } from "./state";

const blank = () => ({
  running: false,
  stopping: false,
  error: "",
  /** What the last check came to, if it left nothing to show. */
  outcome: "",
  /** In the order of the paper. Those of the open file are always where the editor has them. */
  suggestions: [] as Suggestion[],
  /** The one being looked at, or looked at last. */
  selected: null as number | null,
});
export const grammar = reactive(blank());

/** Requests are numbered, so an answer that comes after its project has closed is dropped. */
let current = 0;
let nextId = 0;
let finished = 0;

export function resetGrammar() {
  current++;
  Object.assign(grammar, blank());
}

// --- The request ------------------------------------------------------------

/** Reads the saved files and builds what a check would send. Nothing is sent. */
export async function prepareCheck(sections: string[], choice: Choice): Promise<Prepared> {
  await flushSave();
  if (state.saveState === "error" || state.conflict) throw new Error("Save your changes first.");
  return ai.prepareGrammar(sections, choice);
}

/** The prose in a request, as someone would read it. */
export const prose = (prepared: Prepared) => (JSON.parse(prepared.input) as { text: string }[]).map(p => p.text);

/**
 * Sends what was shown, or nothing: if the text or the recipient is no longer that, it returns
 * what would go now and waits for another click.
 */
export async function check(shown: Prepared, sections: string[], choice: Choice): Promise<Prepared | null> {
  const generation = session.generation;
  const now = await prepareCheck(sections, choice);
  if (generation !== session.generation || grammar.running) return null;
  if (!sameChoice(shown.choice, choice) || now.input !== shown.input || now.withheld !== shown.withheld) return now;
  void send(now);
  return null;
}

async function send({ id, choice }: Prepared) {
  const request = ++current;
  Object.assign(grammar, blank(), { running: true });
  try {
    const answer = await ai.sendGrammar(id, choice);
    if (request !== current || grammar.stopping) return;
    grammar.suggestions = arrange(answer.suggestions);
    const unusable = answer.discarded + answer.suggestions.length - grammar.suggestions.length;
    if (!grammar.suggestions.length) grammar.outcome = unusable ? "No usable suggestions" : "No issues";
    finished = Date.now();
  } catch (error) {
    if (request === current && !grammar.stopping) grammar.error = errorMessage(error);
  } finally {
    if (request === current) grammar.running = grammar.stopping = false;
  }
}

/** The suggestions that still fit what is in the editor and on disk, file by file. */
function arrange(answer: Suggestion[]) {
  return [...new Set(answer.map(s => s.path))].flatMap(path => {
    const text = (path === state.openPath && editorBridge.getContent?.()) || state.texts[path];
    const found = answer.filter(s => s.path === path).map(s => ({ ...s, id: nextId++ }));
    return (text === undefined ? found : placeAll(text, found)).sort((a, b) => a.from - b.from);
  });
}

export function stopCheck() {
  grammar.stopping = true;
  void ai.cancelGrammar();
  editorBridge.focus?.();
}

// --- The suggestions --------------------------------------------------------

const find = (id: number | null) => grammar.suggestions.find(s => s.id === id);

/** Called by the editor: where the open file's suggestions are now. Lost ones are gone. */
export function suggestionsMoved(path: string | null, found: Suggestion[]) {
  // Something was written after the verdict.
  if (Date.now() - finished > 5000) grammar.outcome = "";
  if (!grammar.suggestions.length) return;
  const now = new Map(found.map(s => [s.id, s]));
  const kept = grammar.suggestions.filter(s => s.path !== path || now.has(s.id));
  for (const s of kept) Object.assign(s, now.get(s.id));
  if (kept.length !== grammar.suggestions.length) grammar.suggestions = kept;
}

const card = () => h(SuggestionCard);
const CARD = "suggestion";
export const cardOpen = () => popover.value?.base.id === CARD;

/** Beside the word. While the page is still scrolling to it, the card waits where it is. */
function anchorTo(id: number): Anchor {
  const until = performance.now() + 400;
  const focus = () => editorBridge.focus?.();
  let last = editorBridge.suggestionBox?.(id) ?? null;
  return () => {
    const box = editorBridge.suggestionBox?.(id) ?? null;
    if (!box && performance.now() > until) return null;
    last = box ?? last;
    const { left, top, right, bottom } = last ?? { left: 0, top: 0, right: 0, bottom: 0 };
    const target = { left, top, right, bottom, focus };
    return target;
  };
}

/** Opens its file if needed, scrolls to it and shows its card. */
export async function showSuggestion(id: number) {
  const suggestion = find(id);
  if (!suggestion) return;
  const { path } = suggestion;
  const generation = session.generation;
  if (state.openPath !== path) {
    closePopover();
    await openFile(path);
    await nextTick();
    if (generation !== session.generation) return;
    if (state.openPath !== path && findNode(path)) return;
  }
  // Opening the file has dropped what no longer fits it.
  if (state.openPath !== path || !find(id)) {
    dismissSuggestion(id);
    return notify("That text has changed, so the suggestion was dropped.");
  }
  showSource();
  grammar.selected = id;
  const quiet = cardOpen();
  editorBridge.revealSuggestion?.(id);
  openPopover({ id: CARD, anchor: anchorTo(id), label: "Suggestion", width: 286, body: card, quiet });
}

/** The next or previous one, around the whole paper. */
export function stepSuggestion(by: 1 | -1) {
  const list = grammar.suggestions;
  if (!list.length) return;
  let at = list.findIndex(s => s.id === grammar.selected);
  // Nothing looked at yet: start with the file that is open.
  if (at < 0) at = Math.max(0, list.findIndex(s => s.path === state.openPath)) - by;
  return showSuggestion(list[(at + by + list.length) % list.length].id);
}

/** After one is dealt with: on to the next in this file, or out of the card. */
function moveOn(at: number, path: string) {
  const list = grammar.suggestions;
  const next = [...list.slice(at), ...list.slice(0, at)].find(s => s.path === path);
  if (next) return void showSuggestion(next.id);
  closePopover();
  // Those in other files are one press away, on the count.
  grammar.selected = list[at - 1]?.id ?? null;
  const count = list.length ? place("suggestions") : undefined;
  if (count) count.focus({ preventScroll: true });
  else editorBridge.focus?.();
}

export function dismissSuggestion(id: number) {
  const at = grammar.suggestions.findIndex(s => s.id === id);
  if (at < 0) return;
  const { path } = grammar.suggestions[at];
  grammar.suggestions = grammar.suggestions.filter(s => s.id !== id);
  if (cardOpen()) moveOn(at, path);
}

/** Applies one correction in the editor, as one undo step. */
export function acceptSuggestion(id: number) {
  const at = grammar.suggestions.findIndex(s => s.id === id);
  const s = grammar.suggestions[at];
  if (!s || s.path !== state.openPath) return;
  const change = { from: s.from, to: s.to, expected: s.original, insert: s.replacement };
  if (!editorBridge.applyChanges?.([change])) {
    dismissSuggestion(id);
    return notify("That text has changed, so the suggestion was dropped.");
  }
  grammar.suggestions = grammar.suggestions.filter(other => other.id !== id);
  moveOn(at, s.path);
}
