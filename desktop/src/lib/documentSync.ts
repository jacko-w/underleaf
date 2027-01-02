import { invoke } from "@tauri-apps/api/core";
import { diff3Merge } from "node-diff3";

export interface SyncFile {
  path: string;
  local: string | null;
  remote: string | null;
  base: string | null;
  version: number | null;
  blocked: string | null;
  hasRemote: boolean;
}

export interface Part {
  text: string | null;
  conflict?: { local: string; base: string; remote: string };
}

export interface Proposal {
  file: SyncFile;
  parts: Part[];
  selected: boolean;
  label: string;
}

export interface Draft {
  projectId: string;
  proposals: Proposal[];
  /** Combined text whose inputs have changed since, by path. */
  earlier?: Record<string, string>;
}

export function lines(text: string) {
  return text.match(/[^\n]*\n|[^\n]+$/g) ?? [];
}

export function propose(file: SyncFile): Proposal {
  const { local, remote, base } = file;
  if (file.blocked) return { file, parts: [], selected: false, label: "Skipped" };
  if (remote === null) return { file, parts: [{ text: local }], selected: false, label: "Create on Overleaf" };
  if (local === null) return { file, parts: [{ text: remote }], selected: false, label: "Download" };
  if (local === base) return { file, parts: [{ text: remote }], selected: true, label: "Pull" };
  if (remote === base) return { file, parts: [{ text: local }], selected: true, label: "Push" };
  if (base === null) throw new Error("Missing common version");

  const parts = diff3Merge(lines(local), lines(base), lines(remote)).map(({ ok, conflict }) => {
    if (ok) return { text: ok.join("") };
    return {
      text: null,
      conflict: { local: conflict.a.join(""), base: conflict.o.join(""), remote: conflict.b.join("") },
    };
  });
  return { file, parts, selected: true, label: parts.some(p => p.conflict) ? "Conflict" : "Merge" };
}

export function result(proposal: Proposal) {
  if (proposal.file.blocked || proposal.parts.some(part => part.text === null)) return null;
  return proposal.parts.map((part, i) => {
    const text = part.text!;
    // A typed replacement should not swallow the next unchanged line.
    if (part.conflict && text && i + 1 < proposal.parts.length && !text.endsWith("\n")) return text + "\n";
    return text;
  }).join("");
}

/** A stretch to compare: text against one copy, or a conflict in its place. Lines count from 1. */
export interface Segment {
  before: string;
  after: string;
  beforeLine: number;
  afterLine: number;
  part?: Part;
}

/** The whole file in order, against the copy on one side. */
export function segments(proposal: Proposal, side: "local" | "remote"): Segment[] {
  const { file, parts } = proposal;
  const whole = lines(file[side] ?? "");
  const found = parts.some(part => part.conflict)
    ? diff3Merge(lines(file.local!), lines(file.base!), lines(file.remote!)).flatMap(block => block.conflict ?? [])
    : [];
  const out: Segment[] = [];
  let at = 0;
  let afterLine = 1;
  let after = "";
  const add = (until: number, part?: Part) => {
    const before = whole.slice(at, until).join("");
    const text = part ? part.text ?? part.conflict!.local : after;
    if (before || text || part) out.push({ before, after: text, beforeLine: at + 1, afterLine, part });
    afterLine += lines(text).length;
    at = until;
  };
  for (const part of parts) {
    if (!part.conflict) {
      after += part.text;
      continue;
    }
    const { aIndex, a, bIndex, b } = found.shift()!;
    const start = side === "local" ? aIndex : bIndex;
    add(start);
    after = "";
    add(start + (side === "local" ? a : b).length, part);
  }
  add(whole.length);
  return out;
}

/** The proposal for a file that was compared again, with what was already decided about it. */
export function renew(old: Proposal, file: SyncFile): Proposal {
  if (sameInputs(old.file, file)) return { ...old, file };
  const next = propose(file);
  // Leaving a file out holds whatever happens to it. Adding one only holds for the same kind of change.
  if (!file.blocked && (old.label === next.label || !old.selected)) next.selected = old.selected;
  // An identical conflict has an identical answer, wherever it has moved to.
  const settled = old.parts.filter(part => part.conflict && part.text !== null);
  for (const part of next.parts) {
    const at = part.conflict ? settled.findIndex(o => JSON.stringify(o.conflict) === JSON.stringify(part.conflict)) : -1;
    if (at >= 0) part.text = settled.splice(at, 1)[0].text;
  }
  return next;
}

export function sameInputs(a: SyncFile, b: SyncFile) {
  return a.path === b.path && a.local === b.local && a.remote === b.remote && a.base === b.base && !a.blocked && !b.blocked;
}

export const documentSync = {
  compare: () => invoke<{ projectId: string; files: SyncFile[] }>("compare_overleaf"),
  apply: (projectId: string, resolutions: { file: SyncFile; text: string }[], release = false) =>
    invoke<void>("sync_overleaf", { projectId, resolutions, release }),
  /** Empty text forgets it. */
  saveDraft: (draft: string) => invoke("sync_draft", { kind: "sync", draft }),
  loadDraft: () => invoke<string | null>("sync_draft", { kind: "sync", draft: null }),
  copy: (projectId: string, path: string, parent: string) => invoke("copy_remote_file", { projectId, path, parent }),
};
