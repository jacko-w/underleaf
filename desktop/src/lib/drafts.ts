// Unsent comments and replies survive a relaunch. They are stored with the project's local
// history, and only ever posted from the review dialog.
import { invoke } from "@tauri-apps/api/core";
import { watch } from "vue";
import { notify, state } from "./state";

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
export function moveReviewDrafts() {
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
