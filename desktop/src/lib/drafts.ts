// What someone has typed but not used yet.
//
// useDraft() keeps a field through anything that unmounts its view: another tool on that side, Clear
// desk, a change of layout. It lasts until the app closes.
//
// Unsent comments and replies survive a relaunch. They are stored with the project's local
// history, and only ever posted from the review dialog.
import { invoke } from "@tauri-apps/api/core";
import { ref, watch, type Ref } from "vue";
import { notify, state } from "./state";

const kept = new Map<string, Ref>();

/** A ref that outlives its component, kept for the open project under `key`. */
export function useDraft<T>(key: string, initial: () => T): Ref<T> {
  const id = `${state.info?.root ?? ""}\n${key}`;
  let draft = kept.get(id);
  if (!draft) kept.set(id, (draft = ref(initial())));
  return draft as Ref<T>;
}

/** Forgets a draft once it has been used or discarded. The next useDraft() starts again. */
export function dropDraft(key: string) {
  kept.delete(`${state.info?.root ?? ""}\n${key}`);
}

/** The project whose saved drafts are loaded; nothing is written before that. */
let loaded: string | null = null;
let timer: ReturnType<typeof setTimeout> | undefined;
let pending = false;
let writing: Promise<unknown> = Promise.resolve();

export function flushReviewDrafts() {
  clearTimeout(timer);
  if (!pending) return writing;
  pending = false;
  const draft = JSON.stringify([...state.reviewDrafts]);
  writing = writing
    .then(() => invoke("sync_draft", { kind: "review", draft }))
    .catch(() => notify("Couldn’t save the review draft on this Mac.", "error"));
  return writing;
}

function schedule() {
  if (!loaded || loaded !== state.info?.root) return;
  pending = true;
  clearTimeout(timer);
  timer = setTimeout(flushReviewDrafts, 400);
}

watch(() => JSON.stringify([...state.reviewDrafts]), schedule);

export async function loadReviewDrafts() {
  const root = state.info?.overleafName ? state.info.root : null;
  if (!root) return;
  try {
    const data = await invoke<string | null>("sync_draft", { kind: "review", draft: null });
    if (state.info?.root !== root) return;
    for (const [key, text] of data ? (JSON.parse(data) as [string, string][]) : []) {
      if (!state.reviewDrafts.has(key)) state.reviewDrafts.set(key, text);
    }
    loaded = root;
    schedule();
  } catch {
    notify("Couldn’t open the saved review drafts.", "error");
  }
}

/** The open project was renamed: its drafts move with it. */
export function moveDrafts(from: string) {
  const to = state.info?.root;
  for (const [id, draft] of [...kept]) {
    if (!to || !id.startsWith(from + "\n")) continue;
    kept.delete(id);
    kept.set(to + id.slice(from.length), draft);
  }
  if (!loaded || !state.info) return;
  loaded = state.info.root;
  schedule();
}

export function resetReviewDrafts() {
  clearTimeout(timer);
  pending = false;
  loaded = null;
  state.reviewDrafts.clear();
}
