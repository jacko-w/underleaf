// The open project's Overleaf review: one snapshot for the list, the marks in the text and the
// count on the Review circle. Reading it never writes. Only post() does, from ReviewDialog.vue.
import { computed, nextTick, reactive } from "vue";
import { openTool, showSource } from "./desk";
import { openFile, syncContentFromEditor } from "./files";
import { overleaf, type OverleafError, type Review, type ReviewAction } from "./overleaf";
import { lineColumn } from "./references";
import {
  draftKey, newComments, placeDraft, reviewKey, reviewPassages, type NewComment, type Passage, type ReviewItem,
} from "./review";
import { ancestors, editorBridge, fileKind, findNode, session, state } from "./state";

export const filters = ["Open", "Changes", "Resolved"] as const;
export type Filter = (typeof filters)[number];

const blank = () => ({
  /** Null until a review has been seen, which is not the same as an empty one. */
  data: null as Review | null,
  /** `data` came from Overleaf since the last failure. Otherwise it is a saved copy. */
  live: false,
  busy: false,
  error: null as OverleafError | null,
  checkedAt: 0,
  filter: "Open" as Filter,
  single: false,
  /** Key of the comment, change or new comment being looked at. */
  selected: "",
  /** A new comment with nothing typed in it yet. The others are in state.reviewDrafts. */
  blankDraft: "",
  /** The file that was open before a comment in another one was followed. */
  jump: null as { from: string; to: string } | null,
  /** Some text is selected in the source. */
  passage: false,
});
export const review = reactive(blank());

/** Writing is local, so a pause allows it. Everything sent to Overleaf needs a live review. */
export const canDraft = computed(() => !!state.incognito || !review.error);
export const canAct = computed(() => review.live && !state.incognito);

function once<T extends ReviewItem>(items: T[] = []) {
  return [...new Map(items.map(item => [reviewKey(item), item])).values()];
}
export const groups = computed(() => {
  const threads = once(review.data?.comments);
  return {
    Open: threads.filter(thread => !thread.resolved),
    Changes: once(review.data?.changes),
    Resolved: threads.filter(thread => thread.resolved),
  };
});
const items = computed<ReviewItem[]>(() => filters.flatMap(name => groups.value[name] as ReviewItem[]));
const selectedItem = computed(() => items.value.find(item => reviewKey(item) === review.selected));

// As text, so that typing in a draft does not count as a change.
const draftKeys = computed(() => JSON.stringify([...state.reviewDrafts.keys(), review.blankDraft].filter(Boolean)));
export const drafts = computed(() => newComments(JSON.parse(draftKeys.value), review.data?.projectId));

/** What the text marks: everything open, and a resolved thread while it is being looked at. */
export const marked = computed(() => {
  const chosen = selectedItem.value;
  const open: ReviewItem[] = [...groups.value.Open, ...groups.value.Changes];
  return chosen && !open.includes(chosen) ? [...open, chosen] : open;
});

export function passagesIn(path: string | null, source: string): Passage[] {
  return [
    ...reviewPassages(marked.value, path, source, !review.live),
    ...drafts.value.filter(draft => draft.path === path).flatMap(draft => {
      const from = placeDraft(draft, source);
      return from === null ? [] : [{ key: draft.key, kind: "comment" as const, from, to: from + draft.text.length }];
    }),
  ];
}

/** Text of a project file as the editor counts it, or undefined if it has not been read. */
export function sourceOf(path: string) {
  const text = path === state.openPath && state.openKind === "text" ? state.content : state.texts[path];
  return text?.replaceAll("\r\n", "\n");
}

/** Keys of everything that has no certain place in the local files. */
export const unplaced = computed(() => {
  const missing = new Set<string>();
  const files = new Map<string, ReviewItem[]>();
  for (const item of items.value) files.set(item.path, [...files.get(item.path) ?? [], item]);
  for (const [path, all] of files) {
    const source = sourceOf(path);
    // A file that is there but unread says nothing about its comments yet.
    if (source === undefined && findNode(path)) continue;
    const placed = new Set(reviewPassages(all, path, source ?? "", !review.live).map(passage => passage.key));
    for (const item of all) if (!placed.has(reviewKey(item))) missing.add(reviewKey(item));
  }
  for (const draft of drafts.value) {
    const source = sourceOf(draft.path);
    if (source === undefined ? !findNode(draft.path) : placeDraft(draft, source) === null) missing.add(draft.key);
  }
  return missing;
});

// ---------------------------------------------------------------------------
// Looking
// ---------------------------------------------------------------------------

/** Selects a comment, change or draft, and shows the list it is in. */
export function select(key: string) {
  review.selected = key;
  const group = filters.find(name => groups.value[name].some((item: ReviewItem) => reviewKey(item) === key));
  review.filter = group ?? "Open";
}

/** Brings the selected passage into view, in whichever file it is. The caret does not move. */
export async function follow(path: string) {
  const node = findNode(path);
  if (!node || node.isDir || fileKind(path) !== "text") return;
  const from = state.openPath;
  if (from !== path) {
    await openFile(path);
    if (state.openPath !== path) return;
    const first = review.jump?.to === from ? review.jump.from : from;
    review.jump = first && first !== path ? { from: first, to: path } : null;
    for (const dir of ancestors(path)) state.expanded[dir] = true;
  }
  showSource();
  await nextTick();
  editorBridge.revealReview?.();
}

/** Where "Return to …" goes, while the file a comment led to is still open. */
export const returnTo = computed(() => review.jump?.to === state.openPath ? review.jump!.from : null);
export async function goBack() {
  const path = returnTo.value;
  if (!path) return;
  await openFile(path);
  review.jump = null;
  editorBridge.focus?.();
}

/** Starts a comment on the selected text. It stays on this Mac until it is posted. */
export function startComment() {
  syncContentFromEditor();
  const selection = editorBridge.selection?.();
  if (!selection?.text.trim() || state.openKind !== "text" || !state.openPath) return;
  const key = draftKey(review.data?.projectId ?? "", { kind: "add", path: state.openPath, ...selection, body: "" });
  review.blankDraft = key;
  select(key);
  openTool("review", { quiet: true });
}

export function dropDraft(key: string) {
  state.reviewDrafts.delete(key);
  if (review.blankDraft === key) review.blankDraft = "";
  if (review.selected === key) review.selected = "";
}

/** The action that posts a new comment where its passage is now, or null if that is unclear. */
export function addAction(draft: NewComment): ReviewAction | null {
  const body = state.reviewDrafts.get(draft.key)?.trim();
  const source = sourceOf(draft.path);
  const position = source === undefined ? null : placeDraft(draft, source);
  return body && position !== null ? { kind: "add", path: draft.path, position, text: draft.text, body } : null;
}

// ---------------------------------------------------------------------------
// Exchanges
// ---------------------------------------------------------------------------

export function resetReview() {
  Object.assign(review, blank());
  reading = null;
}

export async function loadSavedReview() {
  const project = session.generation;
  const saved = await overleaf.cachedReview().catch(() => null);
  if (saved && !review.data && project === session.generation) review.data = saved;
}

let reading: Promise<void> | null = null;
/** Counts writes, so a review read before one is never shown after it. */
let writes = 0;

/** Reads the review again. While the project is local only, it stays with the saved copy. */
export function refresh(signIn = false) {
  return (reading ??= read(signIn));
}

async function read(signIn: boolean) {
  const project = session.generation;
  const here = () => project === session.generation;
  review.busy = true;
  try {
    if (!review.data) await loadSavedReview();
    if (signIn && !state.incognito) await overleaf.signIn();
    while (here()) {
      if (state.incognito) {
        review.live = false;
        review.error = null;
        return;
      }
      const before = writes;
      const fresh = await overleaf.review();
      if (before !== writes) continue;
      if (!here()) return;
      Object.assign(review, { data: fresh, live: true, error: null, checkedAt: Date.now() });
      return;
    }
  } catch (reason) {
    if (!here()) return;
    const problem = reason as OverleafError;
    review.live = false;
    review.error = problem.kind === "incognito" ? null : problem;
  } finally {
    if (here()) {
      review.busy = false;
      reading = null;
    }
  }
}

/** Sends one confirmed action to Overleaf. `draft` is forgotten once it has arrived. */
export async function post(action: ReviewAction, draft?: string) {
  const project = session.generation;
  if (!review.data || !canAct.value) throw { kind: "incognito" } satisfies OverleafError;
  await overleaf.applyReview(review.data.projectId, action);
  if (project !== session.generation) return;
  writes++;
  const known = new Set(items.value.map(reviewKey));
  applyLocally(action);
  if (draft) dropDraft(draft);
  if (action.kind !== "add") return void refresh();
  const shown = review.data.comments.at(-1)!;
  select(reviewKey(shown));
  void refresh().then(() => {
    if (review.selected !== reviewKey(shown)) return;
    const arrived = groups.value.Open.find(thread =>
      !known.has(reviewKey(thread)) && thread.path === action.path && thread.selectedText === action.text);
    if (arrived) select(reviewKey(arrived));
  });
}

/** A comment shown before Overleaf has given it an id. */
export const isLocal = (item: ReviewItem) => "threadId" in item && item.threadId.startsWith("local-");

/** Shows the result at once. The refresh that follows replaces it. */
function applyLocally(action: ReviewAction) {
  const data = review.data!;
  const message = (content: string) => ({
    id: `local-${Date.now()}`, content, timestamp: Date.now(), user: { name: "You", first_name: null, last_name: null },
  });
  if (action.kind === "add") {
    data.comments.push({
      threadId: `local-${Date.now()}`, docId: "", path: action.path, position: action.position,
      ...lineColumn(sourceOf(action.path) ?? "", action.position),
      context: null, selectedText: action.text, resolved: false, messages: [message(action.body)],
    });
    return;
  }
  const thread = data.comments.find(item => item.threadId === action.id);
  if (action.kind === "reply") thread?.messages.push(message(action.body));
  else {
    if (action.kind === "accept" || action.kind === "reject") data.changes = data.changes.filter(item => item.id !== action.id);
    else if (thread) thread.resolved = action.kind === "resolve";
    review.selected = "";
  }
}
