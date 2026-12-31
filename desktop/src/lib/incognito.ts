// Incognito (local only) editing. Rust enforces the pause and authorises releases; this mirrors
// its state and runs a due release through the ordinary sync path.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { reactive } from "vue";
import { cancelAutoCompile } from "./compile";
import { documentSync, propose, result, type SyncFile } from "./documentSync";
import { flushSave, reloadSyncedFiles } from "./files";
import type { OverleafError } from "./overleaf";
import { notify, state } from "./state";

export interface IncognitoStatus {
  since: number;
  releaseAt: number | null;
  state: "private" | "scheduled" | "overdue" | "running" | "blocked";
  reason: string | null;
  elsewhere: boolean;
}

export const incognito = {
  status: () => invoke<IncognitoStatus | null>("incognito_status"),
  set: (releaseAt: number | null) => invoke<void>("set_incognito", { releaseAt }),
  releaseNow: () => invoke<void>("release_now"),
  end: () => invoke<void>("end_incognito"),
};

export function incognitoLabel(status: IncognitoStatus, now = Date.now()) {
  if (status.state === "blocked") return "Sync needs review";
  if (status.state === "running") return "Syncing…";
  if (status.releaseAt === null) return "Local only until turned off";
  if (status.state === "overdue" || status.releaseAt <= now) return "Sync overdue";
  const at = new Date(status.releaseAt);
  const date = at.toDateString() === new Date(now).toDateString()
    ? ""
    : at.toLocaleDateString(undefined, { day: "numeric", month: "short" }) + " ";
  return "Local only until " + date + at.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
}

export function fullTime(at: number) {
  return new Intl.DateTimeFormat(undefined, {
    weekday: "long", day: "numeric", month: "long", year: "numeric",
    hour: "2-digit", minute: "2-digit", timeZoneName: "long",
  }).format(at);
}

/**
 * What an unattended sync sends. Anything needing a decision is left out, and Rust then stops
 * the release without writing.
 */
export function releaseResolutions(files: SyncFile[]) {
  return files.flatMap(file => {
    // Only on Overleaf, or blocked: not something to send.
    if (file.local === null) return [];
    const text = result(propose(file));
    return text === null ? [] : [{ file, text }];
  });
}

async function readStatus() {
  const root = state.info?.root;
  if (!root) return;
  try {
    const status = await incognito.status();
    if (state.info?.root !== root) return;
    // ⇧⌘S shows the incognito window while paused. Don't swap a sync window in under it.
    if (state.incognito && !status) state.ui.syncOpen = false;
    state.incognito = status;
  } catch {
    // Keep what was last known. Rust refuses exchanges regardless.
  }
}

let reading = Promise.resolve();
/** Reads apply in order, so awaiting one means the state is at least that fresh. */
export function refreshIncognito() {
  return (reading = reading.then(readStatus));
}

export const release = reactive({ running: false, error: null as OverleafError | null });

function failure(reason: unknown) {
  const problem = reason as OverleafError;
  switch (problem.kind) {
    case "syncInterrupted":
      return "Sync needs review. The last write may have reached Overleaf.";
    case "signInRequired":
      return "The scheduled sync is waiting. Sign in from the incognito window.";
    case "folder":
    case "setup":
      return "Scheduled sync: " + problem.message;
    case "incognito":
      return "Nothing was sent: the scheduled sync is no longer authorised.";
    default:
      return "The scheduled sync couldn’t reach Overleaf. It will be retried.";
  }
}

/** Runs a due release, one at a time. */
export async function runRelease() {
  const root = state.info?.root;
  if (!root || release.running) return;
  release.running = true;
  release.error = null;
  const app = document.getElementById("app");
  const open = () => state.info?.root === root;
  const ready = () => open() && !state.conflict && state.saveState === "saved";
  let sent: string[] = [];
  let focused: HTMLElement | null = null;
  let locked = false;
  try {
    await flushSave();
    if (!open()) return;
    if (!ready()) {
      notify("The scheduled sync is waiting: resolve unsaved edits first.", "error");
      return;
    }
    const comparison = await documentSync.compare();
    const resolutions = releaseResolutions(comparison.files);
    await flushSave();
    if (!ready()) return;
    // Typing while files are verified or rewritten could overwrite a collaborator's change.
    if (app && !app.inert && resolutions.length) {
      focused = document.activeElement as HTMLElement | null;
      app.inert = locked = true;
      notify("Syncing with Overleaf. Editing resumes in a moment.");
    }
    cancelAutoCompile();
    sent = resolutions.map(r => r.file.path);
    await documentSync.apply(comparison.projectId, resolutions, true);
    notify("Scheduled sync finished. Incognito editing is off.", "success");
  } catch (reason) {
    release.error = reason as OverleafError;
    notify(failure(reason), "error");
  } finally {
    try {
      if (sent.length && state.info?.root === root) await reloadSyncedFiles(sent);
    } finally {
      if (locked) {
        app!.inert = false;
        focused?.focus();
      }
      release.running = false;
      await refreshIncognito();
    }
  }
}

export function installIncognito() {
  void listen("incognito://changed", () => void refreshIncognito()).catch(() => undefined);
  void listen("incognito://due", () => void runRelease()).catch(() => undefined);
}
