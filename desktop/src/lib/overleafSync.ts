// The open project against its copy on Overleaf: what differs, what was decided about each file,
// and the one way to send it. SyncPanel.vue shows it.
//
//   openSync()     reads the saved work, then compares
//   compare()      reads only. Anything already decided about unchanged text is kept
//   review()       true when the list is fresh and every file in it is settled
//   send(choices)  after the final confirmation. It compares once more, and sends nothing if a
//                  chosen file is no longer what was confirmed
//
// Choices outlive the panel. Work that took thought is also stored on this Mac as it is done.
import { computed, reactive, watch } from "vue";
import { cancelAutoCompile } from "./compile";
import { documentSync, propose, renew, result, sameInputs, type Draft, type Proposal, type SyncFile } from "./documentSync";
import { flushSave, holdEditing, reloadSyncedFiles } from "./files";
import { refreshIncognito } from "./incognito";
import { overleaf, type OverleafError } from "./overleaf";
import { diagnostic } from "./review";
import { notify, session, state } from "./state";

export interface Problem {
  kind: "signIn" | "offline" | "other";
  message: string;
  report?: string;
}
/** One file exactly as it was confirmed. */
export interface Choice {
  file: SyncFile;
  text: string;
  toOverleaf: boolean;
  toMac: boolean;
}

const empty = () => ({
  projectId: "",
  files: [] as Proposal[],
  earlier: {} as Record<string, string>,
  /** The list is the result of a comparison, and not only saved work. */
  ready: false,
  busy: "",
  problem: null as Problem | null,
  notice: "",
  /** The file being compared. */
  open: null as string | null,
  comparedAt: 0,
});
export const sync = reactive(empty());

// ---------------------------------------------------------------------------
// What the list says
// ---------------------------------------------------------------------------

export const groups = ["Choose a version", "To Overleaf", "From Overleaf", "Left as they are"] as const;
export function groupOf(p: Proposal): (typeof groups)[number] {
  if (p.file.blocked) return "Left as they are";
  if (p.label === "Conflict") return "Choose a version";
  return p.label === "Pull" || p.label === "Download" ? "From Overleaf" : "To Overleaf";
}

/** A word about a row that its group does not say. */
export function noteOf(p: Proposal) {
  if (p.label === "Merge") return "Both changed";
  if (p.label === "Create on Overleaf") return "New";
  if (p.label === "Download") return p.file.base === null ? "New" : "Not on this Mac";
  const conflicts = p.parts.filter(part => part.conflict);
  const settled = conflicts.filter(part => part.text !== null);
  if (!settled.length) return "";
  if (settled.length < conflicts.length) return `${settled.length} of ${conflicts.length}`;
  if (settled.every(part => part.text === part.conflict!.remote)) return "Overleaf’s";
  return settled.every(part => part.text === part.conflict!.local) ? "Yours" : "Combined";
}

export const chosen = computed(() => sync.files.filter(p => p.selected && !p.file.blocked));
export const settled = computed(() => chosen.value.length > 0 && chosen.value.every(p => result(p) !== null));

export const choices = (): Choice[] => chosen.value.map(p => {
  const text = result(p)!;
  return { file: p.file, text, toOverleaf: p.file.remote !== text, toMac: p.file.local !== text };
});

// ---------------------------------------------------------------------------
// Work in progress, on this Mac
// ---------------------------------------------------------------------------

/** Nothing is written before the saved work has been read. */
let loaded = false;
let stored = false;
let timer: ReturnType<typeof setTimeout> | undefined;
let pending = false;
let writing: Promise<unknown> = Promise.resolve();

function draft(): Draft | null {
  const worth = Object.keys(sync.earlier).length || sync.files.some(p => p.parts.some(part => part.conflict && part.text !== null));
  return worth ? { projectId: sync.projectId, proposals: sync.files, earlier: sync.earlier } : null;
}

export function flushSyncDraft() {
  clearTimeout(timer);
  if (!pending) return writing;
  pending = false;
  const now = draft();
  if (!now && !stored) return writing;
  stored = !!now;
  const text = now ? JSON.stringify(now) : "";
  return (writing = writing.then(() => documentSync.saveDraft(text)).catch(() => notify("Couldn’t save your sync choices on this Mac.", "error")));
}

watch(
  () => JSON.stringify([
    Object.keys(sync.earlier),
    sync.files.map(p => [p.file.path, p.selected, p.parts.map(part => part.conflict ? part.text : 0)]),
  ]),
  () => {
    if (!loaded) return;
    pending = true;
    clearTimeout(timer);
    timer = setTimeout(flushSyncDraft, 400);
  },
  { flush: "sync" },
);

/** Another project. */
export function resetSync() {
  clearTimeout(timer);
  loaded = stored = pending = false;
  Object.assign(sync, empty());
}

// ---------------------------------------------------------------------------
// Exchanges, one at a time
// ---------------------------------------------------------------------------

const here = (project: number) => project === session.generation;

function explain(reason: unknown): Problem {
  const error = reason as OverleafError;
  switch (error.kind) {
    case "syncInterrupted": {
      const inner = explain(error.reason);
      const done = error.completed ? `${error.completed} ${error.completed === 1 ? "file was" : "files were"} synced. ` : "";
      return { ...inner, message: `${done}The next one may have reached Overleaf, so compare again before sending it. ${inner.message}` };
    }
    case "signInRequired":
      return { kind: "signIn", message: "Your Overleaf session has ended. Your work is kept on this Mac." };
    case "timeout":
      return { kind: "offline", message: "Can’t reach Overleaf. Your work is safe on this Mac." };
    case "folder":
    case "setup":
      return { kind: "other", message: error.message };
    case "invalidResponse":
      return { kind: "other", message: "Couldn’t read the answer from Overleaf.", report: diagnostic(error) };
    case "failed":
      if (error.code === 5) return { kind: "other", message: "One of the copies has just changed. Compare again." };
      if (navigator.onLine === false) return { kind: "offline", message: "You’re offline. Your work is safe on this Mac." };
      return { kind: "other", message: "Couldn’t compare with Overleaf. Check your connection." };
  }
  return { kind: "other", message: reason instanceof Error ? reason.message : "Couldn’t compare with Overleaf." };
}

/** Runs one exchange. While the project is local only it does not even start. */
export async function exchange(busy: string, task: (current: () => boolean) => Promise<unknown>) {
  if (sync.busy || state.incognito || !state.info) return;
  const project = session.generation;
  Object.assign(sync, { busy, problem: null, notice: "" });
  try {
    await task(() => here(project) && !state.incognito);
  } catch (reason) {
    if (!here(project)) return;
    if ((reason as OverleafError).kind === "incognito") await refreshIncognito();
    else sync.problem = explain(reason);
  } finally {
    if (here(project)) sync.busy = "";
  }
}

/** Everything typed has to be on disk, which is what is compared. */
export async function saved() {
  const project = session.generation;
  await flushSave();
  if (!here(project) || state.saveState !== "saved" || state.conflict) throw new Error("Save or settle your edits in the open file first.");
}

async function read(current: () => boolean) {
  await saved();
  const at = Date.now();
  const fresh = await documentSync.compare();
  if (!current()) return;
  const same = sync.projectId === fresh.projectId;
  const old = same ? sync.files : [];
  const files = fresh.files.map(file => {
    const match = old.find(p => p.file.path === file.path);
    return match ? renew(match, file) : propose(file);
  });
  const earlier = same ? { ...sync.earlier } : {};
  for (const p of old) {
    const next = files.find(n => n.file.path === p.file.path);
    const before = p.parts.filter(part => part.conflict && part.text !== null).length;
    const kept = next?.parts.filter(part => part.conflict && part.text !== null).length ?? 0;
    if (before > kept) earlier[p.file.path] = p.parts.map(part => part.text ?? "[not settled]\n").join("");
  }
  for (const path of Object.keys(earlier)) if (!files.some(p => p.file.path === path)) delete earlier[path];
  Object.assign(sync, { projectId: fresh.projectId, files, earlier, ready: true, comparedAt: at });
  if (!files.some(p => p.file.path === sync.open)) sync.open = null;
  return fresh;
}

export function compare(signIn = false) {
  return exchange(signIn ? "Waiting for you to sign in…" : "Comparing with Overleaf…", async current => {
    sync.ready = false;
    if (signIn) {
      await overleaf.signIn();
      if (!current()) return;
      sync.busy = "Comparing with Overleaf…";
    }
    await read(current);
  });
}

export async function openSync() {
  const project = session.generation;
  if (!loaded && state.info) {
    try {
      const data = await documentSync.loadDraft();
      if (!here(project)) return;
      const draft = data ? (JSON.parse(data) as Draft) : null;
      if (!loaded && draft) {
        Object.assign(sync, { projectId: draft.projectId, files: draft.proposals, earlier: draft.earlier ?? {} });
        stored = true;
      }
    } catch {
      if (!here(project)) return;
      notify("Couldn’t open your saved sync choices.", "error");
    }
    loaded = true;
  }
  await compare();
}

/** Compares again if anything was typed since, so what is confirmed is what is there. */
export async function review() {
  const typed = state.saveState !== "saved" || (state.lastSavedAt ?? 0) > sync.comparedAt;
  if (!sync.ready || typed) await compare();
  return sync.ready && !sync.busy && !state.incognito && settled.value;
}

export function send(confirmed: Choice[]) {
  return exchange("Checking both copies…", async current => {
    sync.ready = false;
    const fresh = await read(current);
    if (!fresh || !current()) return;
    const edits = confirmed.flatMap(({ file, text }) => {
      const now = fresh.files.find(f => sameInputs(f, file));
      return now ? [{ file: now, text }] : [];
    });
    if (!edits.length || edits.length < confirmed.length) {
      sync.notice = "Something changed while you were looking, so nothing was sent. Check the list and sync again.";
      return;
    }
    await flushSyncDraft();
    await saved();
    if (!current()) return;
    cancelAutoCompile();
    sync.busy = "Syncing…";
    sync.ready = false;
    const paths = edits.map(edit => edit.file.path);
    const project = session.generation;
    try {
      await holdEditing(async () => {
        try {
          await documentSync.apply(fresh.projectId, edits);
        } finally {
          if (here(project)) await reloadSyncedFiles(paths);
        }
      });
    } catch (reason) {
      // The panel may have been closed meanwhile, and this must still be seen.
      notify(explain(reason).message, "error");
      throw reason;
    }
    if (!here(project)) return;
    sync.files = sync.files.filter(p => !paths.includes(p.file.path));
    for (const path of paths) delete sync.earlier[path];
    Object.assign(sync, { ready: true, open: null, comparedAt: Date.now() });
    await flushSyncDraft();
    notify(`Synced ${paths.length} ${paths.length === 1 ? "file" : "files"}`, "success");
  });
}
