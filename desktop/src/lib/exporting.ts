// The export and section-selection commands (src-tauri/src/visibility.rs and export.rs).
import { invoke } from "@tauri-apps/api/core";
import type { Passage } from "./markdown";
import { keepVisible } from "./verify";

/** Selections are independent: choosing text to export, or to check, never shares it with Ask. */
export type Use = "export" | "ai" | "grammar";

export interface SectionRow {
  id: string;
  level: number;
  title: string;
  path: string;
  line: number;
  state: "visible" | "hidden" | "changed";
  front: boolean;
  blocked: boolean;
}

export interface Outline { sections: SectionRow[]; warnings: string[]; revision: string }

export const visibility = {
  outline: (use: Use) => invoke<Outline>("visibility_outline", { use }),
  set: (use: Use, ids: string[], revision: string) =>
    invoke<void>("set_visibility", { use, ids, revision }).finally(() => {
      if (use === "ai") keepVisible(ids);
    }),
  exportPassages: () => invoke<{ passages: Passage[]; withheld: number }>("export_passages"),
};

export const exportFiles = {
  aux: () => invoke<{ aux: string[]; problems: string[] }>("export_aux"),
  check: (folder: string, names: string[]) => invoke<void>("check_export", { folder, names }),
  write: (folder: string, name: string, data: Uint8Array) =>
    invoke<void>("write_export", data, {
      headers: { folder: encodeURIComponent(folder), name: encodeURIComponent(name) },
    }),
};
