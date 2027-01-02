// Linked results and Verify paper (src-tauri/src/ai/results.rs and verify.rs). Rust reads every
// value and decides every replacement; this only shows them and makes the edits the author ticked.
import { invoke } from "@tauri-apps/api/core";
import { nextTick, reactive } from "vue";
import type { Prepared, Usage } from "./ai";
import type { Attachment } from "./chat";
import type { CheckedChange } from "./editorSessions";
import { flushSave, openFile, save } from "./files";
import { errorMessage } from "./ipc";
import { dirname } from "./latex";
import type { Choice, ProviderId } from "./providers";
import { visible, type Label } from "./references";
import { editorBridge, session, state } from "./state";

export type Statistic = "value" | "mean" | "min" | "max";

export type Select =
  | { kind: "table"; filters: [string, string][]; column: string; statistic: Statistic }
  | { kind: "json"; pointer: string }
  | { kind: "netcdf"; variable: string; ranges: [string, number, number][]; statistic: Statistic };

export interface ResultLink {
  id: string;
  name: string;
  figure: string | null;
  image: string | null;
  /** An approved folder, or null for the project. */
  folder: string | null;
  path: string;
  select: Select;
  units: string;
  scale: number;
  run: string;
}

export interface LinkView extends ResultLink {
  selection: string;
  value: number | null;
  calculation: string | null;
  error: string | null;
  stale: boolean;
}

export type Columns =
  | { kind: "table"; columns: string[]; rows: number }
  | { kind: "json" }
  | { kind: "netcdf"; variables: { name: string; units: string; dimensions: [string, number][] }[] };

export interface Trial {
  value: number;
  calculation: string;
  coordinates: { dimension: string; from: string; to: string }[];
}

export const results = {
  links: () => invoke<LinkView[]>("result_links"),
  files: (folder: string | null) => invoke<string[]>("result_files", { folder }),
  columns: (folder: string | null, path: string) => invoke<Columns>("result_columns", { folder, path }),
  read: (link: ResultLink) => invoke<Trial>("read_result_link", { link }),
  save: (link: ResultLink) => invoke<unknown>("save_result_link", { link }),
  remove: (id: string) => invoke<void>("remove_result_link", { id }),
  figureCurrent: (id: string) => invoke<void>("result_figure_current", { id }),
};

export interface Claim {
  id: number;
  section: string | null;
  path: string | null;
  line: number | null;
  before: string;
  number: string;
  after: string;
  status: "verified" | "outdated" | "conflicting" | "unverifiable";
  reason: string | null;
  replacement: string | null;
  current: string | null;
  why: string;
  link: { name: string; file: string; selection: string; calculation: string | null; figure: string | null; stale: boolean } | null;
}

export interface Finding {
  category: string;
  /** The AI's own assessment. */
  status: "inconsistent" | "unverifiable" | "consistent";
  quote: string;
  explanation: string;
  evidence: string[];
  section: string | null;
  path: string | null;
  line: number | null;
}

export interface Report {
  claims: Claim[];
  findings: Finding[];
  discarded: number;
  outline: string[];
  checked: number;
  total: number;
}

export interface Run {
  /** Who was asked. */
  provider: ProviderId;
  report: Report;
  usage: Usage;
  /** The sections that were sent, to drop the report if fewer may be read. */
  sections: string[];
  /** The sources as they were checked. */
  texts: Record<string, string>;
  applied: number[];
  /** Numbers were changed on the strength of this report. */
  changed: boolean;
}

export const verify = reactive({ paper: null as Run | null });

export function resetVerify() {
  verify.paper = null;
}

/** AI may now read only `ids`: a report on anything more is dropped. */
export function keepVisible(ids: string[]) {
  if (verify.paper?.sections.some(id => !ids.includes(id))) verify.paper = null;
}

/**
 * A linked value as people read it, without the noise of floating point. Only for the screen: Rust
 * compares and writes the value itself.
 */
export const shown = (value: number) => Number.isInteger(value) ? value : Number(value.toPrecision(12));

export const textChanged = (run: Run) =>
  Object.entries(run.texts).some(([path, text]) => state.texts[path] !== undefined && state.texts[path] !== text);

export const prepareVerify = (sections: string[], attachments: Attachment[], choice: Choice) =>
  invoke<Prepared>("verify_prepare", { sections, attachments, choice, apply: true });

export async function sendVerify(id: string, choice: Choice) {
  return invoke<Usage & { report: Report }>("ai_send", { id, choice });
}

/**
 * What a check would send, as something to read: the manuscript under its headings, then each
 * thing that goes with it. Only internal ids are left out; a line that can't be read is shown as it is.
 */
export function sentText(input: string) {
  const cut = (text: string, mark: string) => {
    const at = text.lastIndexOf(mark);
    return at < 0 ? [text, ""] : [text.slice(0, at), text.slice(at + mark.length)];
  };
  const [head, attached] = cut(input.replace(/^Manuscript:\n/, ""), "\n\nAttached:\n");
  const [manuscript, linked] = cut(head, "\n\nLinked results:\n");
  const sections = manuscript.split(/^(?=\[Section: )/m).filter(part => part.trim()).map(part => {
    const [, title = "", text = part] = /^\[Section: (.*)\]\n?([\s\S]*)$/.exec(part) ?? [];
    return { title, text: text.trim() };
  });
  const records = (lines: string) => lines.split("\n").filter(Boolean).map(readable);
  return { sections, linked: records(linked), attached: records(attached) };
}

function plain(value: unknown): string {
  if (Array.isArray(value)) return value.map(plain).join(Array.isArray(value[0]) ? "; " : ", ");
  if (value && typeof value === "object") return Object.entries(value).map(([k, v]) => `${k} ${plain(v)}`).join(", ");
  return String(value);
}

function readable(line: string) {
  try {
    return Object.entries(JSON.parse(line) as Record<string, unknown>)
      // The id only matches the reply to its link.
      .filter(([key, value]) => key !== "id" && value !== null && value !== "" && !(Array.isArray(value) && !value.length))
      .map(([key, value]) => `${key.replaceAll("_", " ")}: ${plain(value)}`).join("\n");
  } catch {
    return line;
  }
}

export async function saveFirst() {
  await flushSave();
  if (state.saveState === "error" || state.conflict) throw new Error("Save your changes first.");
}

interface Edit extends CheckedChange { path: string }

/**
 * Makes the approved changes: one undo step and one save per file. Rust judges everything again
 * first. Nothing is compiled, synced or sent afterwards.
 */
export async function applyUpdates(run: Run, ids: number[]) {
  await saveFirst();
  const generation = session.generation;
  const edits = await invoke<Edit[]>("verify_apply", { ids });
  if (generation !== session.generation) return;
  const files = new Map<string, CheckedChange[]>();
  for (const { path, ...change } of edits) files.set(path, [...(files.get(path) ?? []), change]);

  const back = state.openPath;
  const done: string[] = [];
  try {
    for (const [path, changes] of files) {
      await openFile(path);
      await nextTick();
      if (generation !== session.generation) return;
      if (state.openPath !== path || !editorBridge.applyChanges?.(changes)) {
        throw new Error(`${path} was not changed: its text differs from what was checked.`);
      }
      done.push(path);
      await save();
      if (state.saveState === "error") throw new Error(`${path} was changed but could not be saved.`);
    }
  } catch (error) {
    throw new Error(`${errorMessage(error)} Changed: ${done.join(", ") || "nothing"}.`);
  } finally {
    run.changed ||= done.length > 0;
    run.applied.push(...run.report.claims.filter(c => ids.includes(c.id) && c.path && done.includes(c.path)).map(c => c.id));
    if (back && generation === session.generation) await openFile(back);
  }
}

const IMAGE_EXTENSIONS = ["", ".pdf", ".png", ".jpg", ".jpeg", ".eps", ".svg"];

/** The project file included by the figure that holds `label`, if there is one. */
export function figureImage(label: Label, texts: Record<string, string>, files: string[], main: string | null) {
  const source = visible(texts[label.path] ?? "");
  const opening = [...source.slice(0, label.from).matchAll(/\\begin\{(figure\*?|wrapfigure|subfigure)\}/g)].at(-1);
  if (!opening) return null;
  const end = source.indexOf(`\\end{${opening[1]}}`, label.from);
  const body = source.slice(opening.index, end < 0 ? source.length : end);
  const name = /\\includegraphics\*?\s*(?:\[[^\]]*\]\s*)?\{([^{}]+)\}/.exec(body)?.[1].trim();
  if (!name) return null;
  const paths = Object.values(texts)
    .flatMap(text => [...visible(text).matchAll(/\\graphicspath\s*\{((?:\s*\{[^{}]*\})+)\s*\}/g)])
    .flatMap(match => [...match[1].matchAll(/\{([^{}]*)\}/g)].map(folder => folder[1]));
  // TeX looks from the main document's folder.
  const root = dirname(main ?? label.path);
  for (const folder of ["", ...paths]) {
    for (const extension of IMAGE_EXTENSIONS) {
      const parts: string[] = [];
      for (const part of `${root}/${folder}/${name}${extension}`.split("/")) {
        if (part === "..") parts.pop();
        else if (part && part !== ".") parts.push(part);
      }
      const path = parts.join("/");
      if (files.includes(path)) return path;
    }
  }
  return null;
}
