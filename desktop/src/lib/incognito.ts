// Incognito (local only) editing. Rust enforces the pause and authorises releases; this mirrors
// its state and runs a due release through the ordinary sync path.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { reactive } from "vue";
import { cancelAutoCompile } from "./compile";
import { documentSync, propose, result, type SyncFile } from "./documentSync";
import { flushSave, holdEditing, reloadSyncedFiles } from "./files";
import type { OverleafError } from "./overleaf";
import type { Question } from "./overlay";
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

/** How long it has been on. */
export function elapsed(since: number, now = Date.now()) {
  const minutes = Math.floor((now - since) / 60_000);
  const say = (count: number, unit: string) => `${count} ${unit}${count === 1 ? "" : "s"}`;
  if (minutes < 1) return "less than a minute";
  if (minutes < 60) return say(minutes, "minute");
  if (minutes < 48 * 60) return say(Math.floor(minutes / 60), "hour");
  return say(Math.floor(minutes / 60 / 24), "day");
}

/** Names exactly what one scheduled release will do. It is asked each time, for one time only. */
export const scheduleQuestion = (at: number, project: string, now = Date.now): Question => ({
  title: "Schedule one sync?",
  message: `On ${fullTime(at)}, every edit in “${project}” goes to Overleaf, including edits you make until then. `
    + "New files, figures and conflicts wait for you. Underleaf must be running with this project open.",
  confirm: "Schedule sync",
  still: () => at >= now() + 60_000,
});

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

/** A change to the pause itself, from the popover or the Sync panel. */
export const change = reactive({ busy: false, waiting: false, error: "" });

export async function changeIncognito(task: () => Promise<unknown>): Promise<boolean> {
  if (change.busy) return false;
  Object.assign(change, { busy: true, error: "" });
  // It waits for a sync that is already running.
  const slow = setTimeout(() => (change.waiting = true), 300);
  try {
    await task();
    return true;
  } catch (reason) {
    const problem = reason as OverleafError;
    change.error = problem.kind === "folder" || problem.kind === "setup" ? problem.message : "Couldn’t change Incognito.";
    return false;
  } finally {
    await refreshIncognito();
    clearTimeout(slow);
    change.busy = change.waiting = false;
  }
}

export const release = reactive({ running: false, error: null as OverleafError | null });

function failure(reason: unknown) {
  const problem = reason as OverleafError;
  switch (problem.kind) {
    case "syncInterrupted":
      return "Sync needs review. The last write may have reached Overleaf.";
    case "signInRequired":
      return "The scheduled sync is waiting. Open Sync to sign in.";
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
  const open = () => state.info?.root === root;
  const ready = () => open() && !state.conflict && state.saveState === "saved";
  let sent: string[] = [];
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
    cancelAutoCompile();
    sent = resolutions.map(r => r.file.path);
    const apply = () => documentSync.apply(comparison.projectId, resolutions, true);
    if (sent.length) {
      notify("Syncing with Overleaf. Editing resumes in a moment.");
      await holdEditing(async () => {
        try {
          await apply();
        } finally {
          if (open()) await reloadSyncedFiles(sent);
        }
      });
    } else await apply();
    notify("Scheduled sync finished. Incognito is off.", "success");
  } catch (reason) {
    release.error = reason as OverleafError;
    notify(failure(reason), "error");
  } finally {
    release.running = false;
    await refreshIncognito();
  }
}

export function installIncognito() {
  void listen("incognito://changed", () => void refreshIncognito()).catch(() => undefined);
  void listen("incognito://due", () => void runRelease()).catch(() => undefined);
}
