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

interface Part {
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
}

function lines(text: string) {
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

export function sameInputs(a: SyncFile, b: SyncFile) {
  return a.path === b.path && a.local === b.local && a.remote === b.remote && a.base === b.base && !a.blocked && !b.blocked;
}

export const documentSync = {
  compare: () => invoke<{ projectId: string; files: SyncFile[] }>("compare_overleaf"),
  apply: (projectId: string, resolutions: { file: SyncFile; text: string }[], release = false) =>
    invoke<void>("sync_overleaf", { projectId, resolutions, release }),
  saveDraft: (draft: Draft | null) =>
    invoke("sync_draft", { kind: "sync", draft: draft ? JSON.stringify(draft) : "" }),
  loadDraft: () => invoke<string | null>("sync_draft", { kind: "sync", draft: null }),
  copy: (projectId: string, path: string, parent: string) => invoke("copy_remote_file", { projectId, path, parent }),
};
