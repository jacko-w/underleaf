// Files: the project tree, opening and autosaving files, disk changes and conflicts.
import { nextTick } from "vue";
import { ask } from "@tauri-apps/plugin-dialog";
import { ipc, errorMessage } from "./ipc";
import { type BibEntry, basename, dirname, duplicateNames, extractBibKeys, walkIncludes } from "./latex";
import { loadsPackage, parseReferences } from "./references";
import { allFiles, editorBridge, fileKind, findNode, guarded, notify, session, state } from "./state";
import { scheduleAutoCompile } from "./compile";
import { dropSession, renameSession } from "./editorSessions";
import { grammar } from "./grammarActions";
import { type Match, replaceMatches } from "./projectSearch";

// ---------------------------------------------------------------------------
// File tree
// ---------------------------------------------------------------------------

export async function refreshTree() {
  const tree = await guarded(() => ipc.getTree());
  if (tree) state.tree = tree;
}

/** Folder that new files go into: the selected folder, or the selected file's folder. */
export function targetFolder(): string {
  const sel = state.selectedPath;
  if (!sel) return "";
  const node = findNode(sel);
  return node?.isDir ? sel : dirname(sel);
}

const labelCache = new Map<string, { text: string; parsed: ReturnType<typeof parseReferences> }>();
const bibCache = new Map<string, { text: string; keys: BibEntry[] }>();

export async function indexProject(skip?: Set<string>) {
  const gen = session.generation;
  const paths = allFiles(state.tree).filter((p) => /\.(tex|bib)$/.test(p) && !skip?.has(p));
  const entries = await Promise.all(
    paths.map(async (p) => [p, await ipc.readFile(p).catch(() => "")] as const),
  );
  if (gen !== session.generation) return;
  for (const [p, text] of entries) {
    // Don't clobber the open file if the user already started editing it.
    if (p === state.openPath && state.texts[p] !== undefined) continue;
    state.texts[p] = text;
  }
  state.indexed = true;
}

function referencesIn(path: string) {
  let cached = labelCache.get(path);
  if (!cached || cached.text !== state.texts[path]) {
    cached = { text: state.texts[path], parsed: parseReferences(path, state.texts[path]) };
    labelCache.set(path, cached);
  }
  return cached.parsed;
}

function texPaths() {
  return Object.keys(state.texts).filter((p) => p.endsWith(".tex"));
}

export function projectLabels(): string[] {
  syncContentFromEditor();
  return [...new Set(texPaths().flatMap((p) => referencesIn(p).labels.map((l) => l.key)))];
}

/** Labels and references of the main document, or of every source if the open file isn't part of it. */
export function projectReferences({ sync = true } = {}) {
  // Passive callers must not mark the open file as edited.
  if (sync) syncContentFromEditor();
  const all = texPaths();
  const walk = state.mainDocument ? walkIncludes(state.mainDocument, state.texts) : null;
  const paths = walk && state.openPath && walk.files.includes(state.openPath) ? walk.files : all;
  const parsed = paths.map(referencesIn);
  const texts = all.map((p) => state.texts[p]);
  // Only call a reference missing when every place its label could come from has been read.
  const checkMissing = state.indexed && !walk?.unresolved &&
    !loadsPackage(texts, "xr") && !loadsPackage(texts, "xr-hyper") &&
    !texts.some((text) => text.includes("\\externaldocument"));
  return { labels: parsed.flatMap((p) => p.labels), uses: parsed.flatMap((p) => p.uses), checkMissing };
}

export function projectBibKeys(): BibEntry[] {
  syncContentFromEditor();
  const out: BibEntry[] = [];
  for (const [p, text] of Object.entries(state.texts)) {
    if (!p.endsWith(".bib")) continue;
    let cached = bibCache.get(p);
    if (!cached || cached.text !== text) {
      cached = { text, keys: extractBibKeys(text) };
      bibCache.set(p, cached);
    }
    out.push(...cached.keys);
  }
  return out;
}

export async function newFile(name: string, dir = targetFolder()) {
  const path = joinPath(dir, name);
  if ((await guarded(() => ipc.createFile(path))) === undefined) return;
  await refreshTree();
  state.expanded[dir] = true;
  if (fileKind(path) === "text") state.texts[path] = "";
  await openFile(path);
}

export async function newFolder(name: string, dir = targetFolder()) {
  const path = joinPath(dir, name);
  if ((await guarded(() => ipc.createFolder(path))) === undefined) return;
  state.expanded[path] = true;
  await refreshTree();
}

function joinPath(dir: string, name: string) {
  return dir ? `${dir}/${name.trim()}` : name.trim();
}

export async function renamePath(from: string, to: string) {
  if (from === to || !(await settleEdits())) return;
  if ((await guarded(() => ipc.rename(from, to))) === undefined) return;
  renameSession(from, to);
  const remap = (p: string | null) =>
    p && (p === from || p.startsWith(from + "/")) ? to + p.slice(from.length) : p;
  state.openPath = remap(state.openPath);
  state.selectedPath = remap(state.selectedPath);
  state.mainDocument = remap(state.mainDocument);
  for (const s of grammar.suggestions) s.path = remap(s.path)!;
  for (const key of Object.keys(state.texts)) {
    const next = remap(key)!;
    if (next !== key) {
      state.texts[next] = state.texts[key];
      delete state.texts[key];
    }
  }
  await refreshTree();
}

export async function deletePath(path: string) {
  const gone = (p: string | null) => !!p && (p === path || p.startsWith(path + "/"));
  // An autosave due during the deletion waits, then finds the file closed instead of recreating it.
  const removed = await betweenSaves(async () => {
    if ((await guarded(() => ipc.remove(path))) === undefined) return false;
    dropSession(path);
    if (gone(state.openPath)) {
      state.openPath = null;
      state.openKind = null;
      state.content = state.savedContent = "";
      state.saveState = "saved";
      state.conflict = null;
    }
    return true;
  });
  if (!removed) return;
  if (gone(state.selectedPath)) state.selectedPath = null;
  for (const key of Object.keys(state.texts)) if (gone(key)) delete state.texts[key];
  await refreshTree();
  if (gone(state.mainDocument)) {
    state.mainDocument = allFiles(state.tree).find((p) => p.endsWith(".tex")) ?? null;
  }
}

export async function importFiles(paths: string[], targetDir = targetFolder()) {
  const name = (p: string) => p.split(/[\\/]/).pop() ?? p;
  // Same-named files from different folders would overwrite each other: upload neither.
  const clashes = duplicateNames(paths);
  if (clashes.size) {
    notify(`Not uploaded: several files are named ${[...clashes].join(", ")}. Rename them or upload them one at a time.`, "error");
    paths = paths.filter((p) => !clashes.has(name(p).toLowerCase()));
    if (!paths.length) return;
  }
  const existing = paths.filter((p) => findNode(targetDir ? `${targetDir}/${name(p)}` : name(p)));
  let overwrite = false;
  if (existing.length) {
    const list = existing.map(name).join(", ");
    overwrite = await ask(
      `${list} already ${existing.length === 1 ? "exists" : "exist"} in ${targetDir || "the project"}. Replace ${existing.length === 1 ? "it" : "them"}?`,
      { title: "Replace files?", kind: "warning", okLabel: "Replace", cancelLabel: "Skip" },
    ).catch(() => false);
    if (!overwrite) paths = paths.filter((p) => !existing.includes(p));
    if (!paths.length) return;
  }
  const imported = await guarded(() => ipc.importFiles(targetDir, paths, overwrite));
  if (!imported) return;
  if (targetDir) state.expanded[targetDir] = true;
  await refreshTree();
  for (const p of imported.filter((p) => /\.(tex|bib)$/.test(p))) {
    state.texts[p] = await ipc.readFile(p).catch(() => "");
  }
  notify(`Uploaded ${imported.length} file${imported.length === 1 ? "" : "s"}`, "success");
}

// ---------------------------------------------------------------------------
// Editing & saving (local-first autosave)
// ---------------------------------------------------------------------------

let saveTimer: ReturnType<typeof setTimeout> | undefined;
let contentSyncTimer: ReturnType<typeof setTimeout> | undefined;
const SAVE_DELAY = 600;
const CONTENT_SYNC_DELAY = 120;

/** Drops a pending autosave (the project is closing; its edits were already flushed). */
export function cancelPendingSave() {
  clearTimeout(saveTimer);
  clearTimeout(contentSyncTimer);
}

export function clearFileCaches() {
  ownWrites.clear();
  labelCache.clear();
  bibCache.clear();
  clearTimeout(contentSyncTimer);
}

/** Pulls the latest text from CodeMirror into reactive state when a consumer needs it now. */
export function syncContentFromEditor() {
  clearTimeout(contentSyncTimer);
  if (state.openKind !== "text" || !state.openPath) return;
  const text = editorBridge.getContent?.();
  if (text == null) return;
  if (text !== state.content) {
    state.content = text;
    if (/\.(tex|bib)$/.test(state.openPath)) state.texts[state.openPath] = text;
  }
  if (state.saveState !== "saving") {
    state.saveState = text === state.savedContent ? "saved" : "unsaved";
  }
}

export async function openFile(path: string, preloadedText?: string) {
  if (path === state.openPath || !(await settleEdits())) return;
  const gen = session.generation;
  const kind = fileKind(path);
  state.selectedPath = path;
  state.binaryData = null;
  if (kind === "text") {
    // Read in the save queue, so a project-wide replace can't change the file behind the read.
    const text = preloadedText !== undefined ? preloadedText : await betweenSaves(() => guarded(() => ipc.readFile(path)));
    if (text === undefined || gen !== session.generation) return;
    clearTimeout(contentSyncTimer);
    state.openPath = path;
    state.openKind = kind;
    state.content = state.savedContent = text;
    state.saveState = "saved";
    if (/\.(tex|bib)$/.test(path)) state.texts[path] = text;
    await nextTick();
    editorBridge.setContent?.(text, path);
  } else {
    clearTimeout(contentSyncTimer);
    state.openPath = path;
    state.openKind = kind;
    const data = (await guarded(() => ipc.readBinary(path))) ?? null;
    if (gen === session.generation && state.openPath === path) state.binaryData = data;
  }
}

/**
 * Lightweight hook called on every CodeMirror edit: avoids serializing the full document
 * on every keystroke while keeping save state, autosave and auto-compile immediate.
 */
export function markContentDirty() {
  if (state.saveState !== "saving") state.saveState = "unsaved";
  clearTimeout(contentSyncTimer);
  contentSyncTimer = setTimeout(syncContentFromEditor, CONTENT_SYNC_DELAY);
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => void save(), SAVE_DELAY);
  if (state.autoCompile) scheduleAutoCompile();
}

/** Called by the editor or tests to apply a full document string immediately. */
export function updateContent(text: string) {
  clearTimeout(contentSyncTimer);
  if (text === state.content) return;
  state.content = text;
  if (state.openPath && /\.(tex|bib)$/.test(state.openPath)) state.texts[state.openPath] = text;
  state.saveState = text === state.savedContent ? "saved" : "unsaved";
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => void save(), SAVE_DELAY);
  if (state.autoCompile) scheduleAutoCompile();
}

/**
 * Contents Underleaf itself wrote recently, per file. The file watcher reports our own
 * autosaves too; matching them here keeps those echoes from looking like external edits.
 */
const ownWrites = new Map<string, string[]>();
function rememberOwnWrite(path: string, content: string) {
  const list = ownWrites.get(path) ?? [];
  list.push(content);
  ownWrites.set(path, list.slice(-8));
}

/** Saves run one at a time, in order: a later save can never be overtaken by an earlier one. */
let saveChain: Promise<void> = Promise.resolve();

export function save(): Promise<void> {
  clearTimeout(saveTimer);
  syncContentFromEditor();
  saveChain = saveChain.then(saveNow, saveNow);
  return saveChain;
}

async function saveNow() {
  syncContentFromEditor();
  const path = state.openPath;
  if (!path || state.openKind !== "text" || state.content === state.savedContent) return;
  // A disk conflict is pending: never overwrite the other version behind the user's back.
  if (state.conflict?.path === path) return;
  const content = state.content;
  state.saveState = "saving";
  rememberOwnWrite(path, content);
  try {
    await ipc.writeFile(path, content);
    if (state.openPath === path) {
      state.savedContent = content;
      const latest = editorBridge.getContent?.() ?? state.content;
      state.saveState = latest === content ? "saved" : "unsaved";
      state.lastSavedAt = Date.now();
    }
  } catch (e) {
    if (state.openPath === path) state.saveState = "error";
    notify(`Could not save ${path}: ${errorMessage(e)}`, "error");
  }
}

/**
 * Runs `task` in the save queue: earlier saves finish first and later ones wait for it. Used for
 * anything that changes what a relative path refers to. `task` must not wait for a save itself.
 */
export function betweenSaves<T>(task: () => Promise<T>): Promise<T> {
  const run = saveChain.then(task, task);
  saveChain = run.then(() => undefined, () => undefined);
  return run;
}

function hasUnsavedEdits() {
  syncContentFromEditor();
  return state.openKind === "text" && !!state.openPath && state.content !== state.savedContent;
}

/**
 * Saves pending edits before leaving the open file. Returns false if the file must stay open:
 * a disk conflict is waiting for a choice, or it can't be saved and the user wants to keep it.
 */
export async function settleEdits(): Promise<boolean> {
  await flushSave();
  const failed = state.saveState === "error";
  if (!hasUnsavedEdits()) return true;
  const name = basename(state.openPath!);
  if (state.conflict) {
    notify(`Choose which version of ${name} to keep first`, "error");
    return false;
  }
  // Typed during the save above: one more round normally catches up.
  if (!failed) await flushSave();
  if (!hasUnsavedEdits()) return true;
  return ask(`Your latest changes to ${name} could not be saved. Discard them and continue?`, {
    title: "Unsaved changes",
    kind: "warning",
    okLabel: "Discard changes",
    cancelLabel: "Keep editing",
  }).catch(() => false);
}

export async function flushSave() {
  syncContentFromEditor();
  if (state.saveState === "unsaved" || state.saveState === "error") await save();
  else await saveChain;
}

/** Resolves a disk conflict: keep the editor's text (and save it) or load the disk version. */
export async function resolveConflict(keep: "mine" | "disk") {
  const c = state.conflict;
  if (!c) return;
  state.conflict = null;
  if (c.path !== state.openPath) return;
  if (keep === "disk") {
    clearTimeout(contentSyncTimer);
    if (c.diskText === null) {
      resolveDeletedOpenFile(c.path);
      return;
    }
    state.content = state.savedContent = c.diskText;
    state.saveState = "saved";
    editorBridge.setContent?.(c.diskText, c.path);
  } else {
    syncContentFromEditor();
    state.savedContent = c.diskText ?? "";
    state.saveState = "unsaved";
    await save();
    await refreshTree();
  }
}

/** Applies edits made outside the app (another editor, or an AI agent through MCP). */
export async function onExternalChange(paths: string[]) {
  syncContentFromEditor();
  const textPaths = paths.filter((p) => /\.(tex|bib)$/.test(p) || p === state.openPath);
  const reads = await Promise.all(
    textPaths.map(async (p) => [p, await ipc.readFile(p).catch(() => null)] as const),
  );
  const readMap = new Map<string, string | null>(reads);

  // Skip a full recursive tree walk when every event is just our own autosave echo.
  const allKnownOwnWrites =
    paths.length > 0 &&
    paths.every((p) => {
      const node = findNode(p);
      if (!node || node.isDir) return false;
      const text = readMap.get(p);
      return text !== undefined && text !== null && !!ownWrites.get(p)?.includes(text);
    });
  if (!allKnownOwnWrites) await refreshTree();

  for (const [p, text] of reads) {
    if (text === null) {
      if (findNode(p)) continue; // still there, unreadable for another reason: leave it alone
      delete state.texts[p];
      labelCache.delete(p);
      bibCache.delete(p);
      if (p === state.openPath && state.openKind === "text") {
        if (state.content === state.savedContent) resolveDeletedOpenFile(p);
        // Deleted while edited: ask, instead of silently recreating it on the next autosave.
        else state.conflict = { path: p, diskText: null };
      }
      continue;
    }
    // Our own autosave coming back through the watcher: nothing changed externally.
    if (ownWrites.get(p)?.includes(text)) continue;
    if (/\.(tex|bib)$/.test(p)) state.texts[p] = text;
    if (p === state.openPath && state.openKind === "text" && text !== state.content) {
      if (state.content === state.savedContent && state.saveState !== "saving") {
        clearTimeout(contentSyncTimer);
        state.content = state.savedContent = text;
        editorBridge.setContent?.(text, p);
        notify(`${basename(p)} was updated on disk`);
      } else {
        // Unsaved edits on both sides: ask instead of overwriting either version.
        clearTimeout(saveTimer);
        state.conflict = { path: p, diskText: text };
      }
    }
  }
  if (state.openPath && state.openKind !== "text" && paths.includes(state.openPath)) {
    state.binaryData = await ipc.readBinary(state.openPath).catch(() => null);
  }
}

function resolveDeletedOpenFile(path: string) {
  state.openPath = null;
  state.openKind = null;
  state.content = state.savedContent = "";
  state.saveState = "saved";
  notify(`${basename(path)} was deleted on disk`);
}

/** A verified pull can match a previous autosave, which the watcher normally ignores. */
export async function reloadSyncedFiles(paths: string[]) {
  for (const path of paths) ownWrites.delete(path);
  await onExternalChange(paths);
}

/**
 * Keeps the text still while synced files are checked and rewritten. Typing then could put back
 * a line a collaborator had just changed.
 */
export async function holdEditing<T>(task: () => Promise<T>): Promise<T> {
  const app = typeof document === "undefined" ? null : document.getElementById("app");
  if (!app || app.inert) return task();
  const focused = document.activeElement as HTMLElement | null;
  app.inert = true;
  try {
    return await task();
  } finally {
    app.inert = false;
    focused?.focus({ preventScroll: true });
  }
}

// ---------------------------------------------------------------------------
// Project-wide replace
// ---------------------------------------------------------------------------

export interface ProjectEdit {
  path: string;
  /** The text that was searched: the editor's for the open file, the file on disk otherwise. */
  text: string;
  matches: Match[];
}

/**
 * Replaces the chosen matches. Nothing changes unless every file still holds the searched
 * text; a failed write stops the run and says which files were already changed.
 */
export async function replaceInProject(edits: ProjectEdit[], replacement: string): Promise<void> {
  if (!(await settleEdits())) return;
  const gen = session.generation;
  if ((await guarded(() => ipc.backups(true))) === undefined) return;

  const changed: string[] = [];
  let inEditor = false;
  const done = await betweenSaves(async () => {
    if (gen !== session.generation) return false;
    const open = state.openKind === "text" ? state.openPath : null;
    const mine = edits.find((e) => e.path === open);
    const others = edits.filter((e) => e !== mine);
    let stale = false;
    for (const { path, text } of others) {
      const disk = await ipc.readFile(path).catch(() => null);
      if (disk === text) continue;
      stale = true;
      if (disk !== null && state.texts[path] !== undefined) state.texts[path] = disk;
    }
    if (gen !== session.generation) return false;
    // Checked and applied without yielding, before anything is written.
    if (!stale && mine) {
      inEditor =
        state.openPath === mine.path && !state.conflict && editorBridge.getContent?.() === mine.text &&
        !!editorBridge.applyChanges?.(
          mine.matches.map(({ from, to }) => ({ from, to, expected: mine.text.slice(from, to), insert: replacement })),
        );
      stale = !inEditor;
      if (inEditor) changed.push(mine.path);
    }
    if (stale) {
      notify("Nothing was replaced: a file changed since the search. Search again.", "error");
      return false;
    }
    for (const { path, text, matches } of others) {
      const next = replaceMatches(text, matches, replacement);
      rememberOwnWrite(path, next);
      try {
        await ipc.writeFile(path, next);
      } catch (e) {
        const list = changed.length ? `Changed: ${changed.join(", ")}.` : "No files were changed.";
        notify(`Replace stopped: could not write ${path}: ${errorMessage(e)}. ${list}`, "error");
        return false;
      }
      changed.push(path);
      if (state.texts[path] !== undefined || /\.(tex|bib)$/.test(path)) state.texts[path] = next;
    }
    return true;
  });
  if (inEditor) await save();
  if (changed.length && state.autoCompile) scheduleAutoCompile();
  if (!done) return;
  if (inEditor && state.saveState === "error") return; // `save` has said why
  const count = edits.reduce((sum, e) => sum + e.matches.length, 0);
  notify(`Replaced ${count} ${count === 1 ? "match" : "matches"}. Earlier text is in Version history.`, "success");
}
