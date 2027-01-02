// Labels and references found in LaTeX source.
import { cleanTitle, readGroup, stripComment } from "./latex";

export type LabelKind = "figure" | "table" | "equation" | "section" | "other";
export interface Label { key: string; kind: LabelKind; caption: string; path: string; line: number; from: number; to: number }
/** `from` and `to` span the key only. */
export interface RefUse { key: string; path: string; from: number; to: number }

const HIDDEN_RE = /\\\\|\\%|\\verb\*?([^\w\s*]).*?\1|%[^\n]*|(\\begin\{(verbatim\*?|lstlisting|minted)\}(?:\[[^\]\n]*\])?)([\s\S]*?)(?=\\end\{\3\}|$(?![\s\S]))/g;
const TOKEN_RE = /\\\\|\\(begin|end)\s*\{([^{}]*)\}|\\(caption|label|part|chapter|section|subsection|subsubsection|paragraph|subparagraph|ref|eqref|autoref|cref|Cref|pageref|nameref|vref)(?![a-zA-Z])\*?/g;
const PLAIN_ENVS = new Set(["document", "center", "minipage", "appendices"]);

const blank = (text: string) => text.replace(/[^\n]/g, " ");

/** Blanks comments and verbatim text, keeping every offset. */
export function visible(text: string) {
  return text.replace(HIDDEN_RE, (match, delimiter, begin, _env, body) => {
    if (begin) return begin + blank(body);
    if (delimiter || match[0] === "%") return blank(match);
    return match;
  });
}

function envKind(name: string): LabelKind | null {
  if (/^(figure\*?|wrapfigure|subfigure)$/.test(name)) return "figure";
  if (/^(table\*?|longtable)$/.test(name)) return "table";
  if (/^(equation|align|gather|multline|eqnarray|flalign|alignat)\*?$/.test(name)) return "equation";
  return null;
}

/** End of a `[...]` argument starting at or after `at`, or `at` if there is none. */
function afterOptions(text: string, at: number) {
  const open = /^\s*\[/.exec(text.slice(at, at + 40));
  if (!open) return at;
  let depth = 0;
  for (let i = at + open[0].length; i < text.length; i++) {
    if (text[i] === "\\") i++;
    else if (text[i] === "{") depth++;
    else if (text[i] === "}") depth--;
    else if (text[i] === "]" && !depth) return i + 1;
  }
  return at;
}

/** The `{...}` argument at or after `at`, and where its content starts. */
function argument(text: string, at: number) {
  const start = at + /^\s*/.exec(text.slice(at, at + 40))![0].length;
  const value = readGroup(text, start);
  return value === null ? null : { value, start: start + 1 };
}

interface Frame { name: string; kind: LabelKind | null; caption: string; start: number; labels: Label[] }

export function parseReferences(path: string, text: string): { labels: Label[]; uses: RefUse[] } {
  const source = visible(text);
  const labels: Label[] = [];
  const uses: RefUse[] = [];
  const stack: Frame[] = [];
  let section: string | null = null;
  let line = 1;
  let counted = 0;

  const addLabel = (raw: string, start: number) => {
    const key = raw.trim();
    if (!key || /[#\\]/.test(key)) return;
    const from = start + raw.indexOf(key);
    for (; counted < from; counted++) if (source[counted] === "\n") line++;
    const frame = [...stack].reverse().find(f => f.kind);
    const other = !frame && stack.some(f => !PLAIN_ENVS.has(f.name));
    const label: Label = {
      key, path, line, from, to: from + key.length,
      kind: frame?.kind ?? (other || section === null ? "other" : "section"),
      caption: frame || other ? "" : section ?? "",
    };
    labels.push(label);
    frame?.labels.push(label);
  };
  const close = (frame: Frame, end: number) => {
    const caption = frame.kind === "equation"
      ? source.slice(frame.start, end).replace(/\\label\s*\{[^{}]*\}/g, "").replace(/\s+/g, " ").trim().slice(0, 80)
      : frame.caption;
    for (const label of frame.labels) label.caption = caption;
  };

  for (const match of source.matchAll(TOKEN_RE)) {
    const [token, boundary, env, command] = match;
    const end = match.index + token.length;
    if (boundary === "begin") {
      const options = afterOptions(source, end);
      stack.push({ name: env, kind: envKind(env), caption: "", start: end, labels: [] });
      // In lists, enumitem's `label=` is a numbering format rather than a key.
      if (options === end || /^(itemize|enumerate|description)\*?$/.test(env)) continue;
      const option = /[[,]\s*label\s*=\s*(\{?)([^,\]{}\s]+)/.exec(source.slice(end, options));
      if (option) addLabel(option[2], end + option.index + option[0].length - option[2].length);
    } else if (boundary === "end") {
      const at = stack.map(f => f.name).lastIndexOf(env);
      if (at >= 0) for (const frame of stack.splice(at)) close(frame, match.index);
    } else if (command) {
      const arg = argument(source, command.endsWith("ref") ? end : afterOptions(source, end));
      if (!arg) continue;
      if (command === "caption") {
        const float = [...stack].reverse().find(f => f.kind === "figure" || f.kind === "table");
        if (float) float.caption = cleanTitle(arg.value).slice(0, 80);
      } else if (command === "label") {
        addLabel(arg.value, arg.start);
      } else if (command.endsWith("ref")) {
        let from = arg.start;
        for (const part of arg.value.split(",")) {
          const key = part.trim();
          if (key && !/[#\\]/.test(key)) {
            const start = from + part.indexOf(key);
            uses.push({ key, path, from: start, to: start + key.length });
          }
          from += part.length + 1;
        }
      } else {
        section = cleanTitle(arg.value).slice(0, 80);
      }
    }
  }
  while (stack.length) close(stack.pop()!, source.length);
  return { labels, uses };
}

const FIGURE_RE = /\\begin\{(figure\*?|wrapfigure|subfigure)\}([\s\S]*?)\\end\{\1\}/g;
const without = (path: string) => path.replace(/\.[a-z]+$/i, "");

/** The caption of the figure that shows this image, wherever in the project it is. */
export function captionFor(image: string, texts: Record<string, string>) {
  for (const text of Object.values(texts)) {
    for (const [, , body] of visible(text).matchAll(FIGURE_RE)) {
      const shows = [...body.matchAll(/\\includegraphics\*?\s*(?:\[[^\]]*\])?\s*\{([^{}]+)\}/g)]
        .some(([, name]) => `/${without(image)}`.endsWith(`/${without(name.trim())}`));
      const at = shows ? body.lastIndexOf("\\caption") : -1;
      if (at < 0) continue;
      const found = argument(body, afterOptions(body, at + "\\caption".length));
      if (found) return cleanTitle(found.value);
    }
  }
  return "";
}

/** 1-based position of a string offset. */
export function lineColumn(text: string, offset: number) {
  const before = text.slice(0, offset).split("\n");
  return { line: before.length, column: before[before.length - 1].length + 1 };
}

export function loadsPackage(texts: string[], name: string) {
  return texts.some(text => {
    const source = text.split("\n").map(stripComment).join("\n");
    return [...source.matchAll(/\\(?:usepackage|RequirePackage)\s*(?:\[[^\]]*\])?\s*\{([^}]*)\}/g)]
      .some(match => match[1].split(",").some(item => item.trim() === name));
  });
}
