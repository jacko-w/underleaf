// Converts selected LaTeX passages to Markdown. Pure: files and numbers are passed in.
// Unknown markup is kept as written, so no text is silently lost.
import { dirname, joinPath, readGroup } from "./latex";
import { parseReferences, visible } from "./references";
import { authorName, reviewPassages } from "./review";
import type { CommentThread } from "./overleaf";

export interface Passage { section: string; path: string; from: number; to: number; line: number; text: string }

export interface Figure {
  /** Project file of the image. */
  path: string;
  page: number;
  name: string;
  number: string | null;
  /** Included only because selected text refers to it. */
  referenced: boolean;
}

export interface ExportInput {
  main: string;
  /** Every project file, to resolve images. */
  files: string[];
  passages: Passage[];
  /** Full `.tex` sources with `\n` line endings. */
  texts: Record<string, string>;
  /** Contents of the `.aux` files. */
  aux: string[];
  comments: CommentThread[];
}

// Private-use characters mark positions and protect finished blocks from reformatting.
const OPEN = "\uE000", CLOSE = "\uE001", CLOSE_END = "\uE002", FIGURE = "\uE003", FIGURE_END = "\uE004";
const KEPT = "\uE005", KEPT_END = "\uE006", INDENT = "\uE007";

const HEADINGS: Record<string, number> = {
  part: 0, addpart: 0, chapter: 1, addchap: 1, section: 2, addsec: 2, subsection: 3,
  subsubsection: 4, paragraph: 5, subparagraph: 6,
};
const HEADING_RE = /\\(part|addpart|chapter|addchap|section|addsec|subsection|subsubsection|paragraph|subparagraph)(?![a-zA-Z])/g;
const MATH_ENVS = /^(math|displaymath|equation|align|alignat|gather|multline|eqnarray|flalign)\*?$/;
const FIGURE_ENVS = /^(figure\*?|wrapfigure|sidewaysfigure|SCfigure)$/;
const FENCED_ENVS = /^(verbatim\*?|Verbatim\*?|lstlisting|minted)$/;
const TABLE_ENVS = /^(table\*?|sidewaystable|tabular\*?|tabularx|longtable)$/;
const CITE_RE = /^(cite|citep|citet|citealp|citealt|parencite|textcite|autocite|footcite)$/;
const REF_RE = /^(ref|eqref|autoref|cref|Cref|pageref|nameref|vref)$/;
const SILENT = new Set(["label", "centering", "noindent", "indent", "newpage", "clearpage", "smallskip", "medskip", "bigskip", "protect", "raggedright", "vspace", "hspace"]);
const WORDS: Record<string, string> = { LaTeX: "LaTeX", TeX: "TeX", ldots: "…", dots: "…" };

interface Span { start: number; end: number }

/** The `{...}` group after whitespace at `at`. */
function group(src: string, at: number) {
  let start = at;
  while (/\s/.test(src[start] ?? "")) start++;
  const value = readGroup(src, start);
  return value === null ? null : { value, start, end: start + value.length + 2 };
}

/** The `[...]` argument at `at`, allowing spaces before it. */
function option(src: string, at: number) {
  let start = at;
  while (src[start] === " " || src[start] === "\t") start++;
  if (src[start] !== "[") return null;
  for (let i = start + 1, depth = 0; i < src.length; i++) {
    if (src[i] === "\\") i++;
    else if (src[i] === "{") depth++;
    else if (src[i] === "}") depth--;
    else if (src[i] === "]" && !depth) return { value: src.slice(start + 1, i), start, end: i + 1 };
  }
  return null;
}

/** Where `\begin{name}`, whose body starts at `from`, ends. */
function environment(src: string, name: string, from: number) {
  const re = new RegExp(`\\\\(begin|end)\\s*\\{${name.replace("*", "\\*")}\\}`, "g");
  re.lastIndex = from;
  let depth = 1;
  for (let match; (match = re.exec(src));) {
    depth += match[1] === "begin" ? 1 : -1;
    if (!depth) return { body: src.slice(from, match.index), end: re.lastIndex };
  }
  return null;
}

/** Blanks everything TeX would skip, keeping offsets. */
function uncommented(text: string) {
  return visible(text).replace(/\\begin\{comment\}[\s\S]*?\\end\{comment\}|\\iffalse(?![a-zA-Z])[\s\S]*?\\fi(?![a-zA-Z])/g,
    match => match.replace(/[^\n]/g, " "));
}

// ---------------------------------------------------------------------------
// Figures of the whole document
// ---------------------------------------------------------------------------

interface Image { file: string; page: number; trimmed: boolean }
interface SourceFigure {
  path: string;
  from: number;
  images: Image[];
  caption: string | null;
  /** Labels of the figure itself, and those of its parts. */
  labels: string[];
  subLabels: string[];
}

const GRAPHICS_RE = /\\includegraphics\*?/g;

function graphics(src: string, at: number) {
  let options = "";
  let end = at;
  for (let found; (found = option(src, end)); end = found.end) options += found.value + ",";
  const file = group(src, end);
  if (!file) return null;
  const page = Number(/(?:^|,)\s*page\s*=\s*(\d+)/.exec(options)?.[1] ?? 1);
  return { file: file.value.trim(), page, trimmed: /(^|,)\s*(trim|clip)\b/.test(options), end: file.end };
}

/** The figure's own content, without its sub-figures. */
function outer(body: string) {
  return body
    .replace(/\\begin\{(subfigure|subtable|minipage)\}[\s\S]*?\\end\{\1\}/g, match => /\\caption/.test(match) ? "" : match)
    .replace(/\\(subfloat|subfigure|subcaptionbox)(?![a-zA-Z])[^\n]*/g, "");
}

function sourceFigure(path: string, from: number, body: string): SourceFigure {
  const images: Image[] = [];
  for (const match of body.matchAll(GRAPHICS_RE)) {
    const image = graphics(body, match.index + match[0].length);
    if (image) images.push(image);
  }
  const own = outer(body);
  const at = /\\caption(?![a-zA-Z*])/.exec(own);
  let caption: string | null = null;
  if (at) {
    const short = option(own, at.index + at[0].length);
    caption = group(own, short?.end ?? at.index + at[0].length)?.value ?? null;
  }
  const keys = (text: string) => [...text.matchAll(/\\label\s*\{([^{}]*)\}/g)].map(m => m[1].trim());
  const labels = keys(own);
  return { path, from, images, caption, labels, subLabels: keys(body).filter(k => !labels.includes(k)) };
}

/** Figures in document order, following includes from the main file's body. */
function documentFigures(main: string, texts: Record<string, string>) {
  const figures: SourceFigure[] = [];
  const graphicsPaths: string[] = [];
  const open = new Set<string>();
  let started = false, ended = false;
  const visit = (path: string) => {
    if (texts[path] === undefined || open.has(path) || ended) return;
    open.add(path);
    const source = uncommented(texts[path]);
    for (const match of source.matchAll(/\\graphicspath\s*(?=\{)/g)) {
      const list = group(source, match.index + match[0].length)?.value ?? "";
      for (const dir of list.matchAll(/\{([^{}]*)\}/g)) graphicsPaths.push(dir[1]);
    }
    const tokens = /\\(begin|end)\s*\{([^{}]*)\}|\\(input|include|subfile)(?![a-zA-Z])\s*\{([^{}]*)\}/g;
    let body = started;
    for (let match; !ended && (match = tokens.exec(source));) {
      const [, boundary, env, , file] = match;
      if (env === "document") {
        if (boundary === "begin") started = body = true;
        else if (path === main || !/\\documentclass/.test(source)) ended = true;
        else break;
      } else if (boundary === "begin" && FIGURE_ENVS.test(env) && body) {
        const found = environment(source, env, tokens.lastIndex);
        if (!found) continue;
        figures.push(sourceFigure(path, match.index, found.body));
        tokens.lastIndex = found.end;
      } else if (file !== undefined && body) {
        const name = file.trim();
        const names = name.endsWith(".tex") ? [name] : [name + ".tex", name];
        const target = [dirname(main), dirname(path)]
          .flatMap(dir => names.map(n => joinPath(dir, n)))
          .find(p => texts[p] !== undefined);
        if (target) visit(target);
      }
    }
    open.delete(path);
  };
  visit(main);
  return { figures, graphicsPaths };
}

/** `\newlabel` entries: the printed number and page of every label. */
export function parseAux(aux: string[]) {
  const labels = new Map<string, { number: string; page: string }>();
  for (const text of aux) {
    for (const match of text.matchAll(/\\newlabel(?=\{)/g)) {
      const key = group(text, match.index + match[0].length);
      const value = key && group(text, key.end);
      if (!key || !value) continue;
      const number = group(value.value, 0);
      const page = number && group(value.value, number.end);
      if (!number || key.value.endsWith("@cref")) continue;
      labels.set(key.value, { number: number.value.replace(/\\relax|[{}\s]/g, ""), page: page?.value ?? "" });
    }
  }
  return labels;
}

// ---------------------------------------------------------------------------
// Comments
// ---------------------------------------------------------------------------

/** Spans a highlight must not cut through. */
function atoms(text: string) {
  const found: Span[] = [];
  const re = /\$\$[\s\S]*?\$\$|\$(?:\\.|[^$\\])*\$|\\\([\s\S]*?\\\)|\\\[[\s\S]*?\\\]|\\begin\s*\{([^{}]*)\}|\\([a-zA-Z]+)\*?|\\./g;
  for (let match; (match = re.exec(text));) {
    const [token, env, command] = match;
    let end = match.index + token.length;
    if (env !== undefined) {
      if (MATH_ENVS.test(env) || FENCED_ENVS.test(env) || TABLE_ENVS.test(env)) {
        end = environment(text, env, end)?.end ?? end;
        re.lastIndex = end;
      }
    } else if (command && (command === "href" || command === "url" || command === "footnote" || command === "includegraphics" || command === "label" || CITE_RE.test(command) || REF_RE.test(command))) {
      for (let next; (next = option(text, end) ?? group(text, end));) {
        end = next.end;
        if (command !== "href" && text[next.start] === "{") break;
      }
      if (command === "href") end = group(text, end)?.end ?? end;
      re.lastIndex = end;
    }
    found.push({ start: match.index, end });
  }
  return found;
}

/** Widens a range until it cuts no element and its braces balance. */
function widen(text: string, from: number, to: number, solid: Span[]) {
  for (let changed = true; changed;) {
    changed = false;
    for (const { start, end } of solid) {
      if (from < end && to > start && !(from <= start && to >= end) && end - start > 1) {
        from = Math.min(from, start);
        to = Math.max(to, end);
        changed = true;
      }
    }
    let depth = 0, unopened = 0;
    for (let i = from; i < to; i++) {
      if (text[i] === "\\") i++;
      else if (text[i] === "{") depth++;
      else if (text[i] === "}") {
        if (depth) depth--;
        else unopened++;
      }
    }
    for (let need = unopened; need && from > 0;) {
      from--;
      if (text[from] === "{" && text[from - 1] !== "\\") need--;
      else if (text[from] === "}" && text[from - 1] !== "\\") need++;
      changed = true;
    }
    for (let need = depth; need && to < text.length; to++) {
      if (text[to] === "\\") to++;
      else if (text[to] === "{") need++;
      else if (text[to] === "}") need--;
      changed = true;
    }
    // A command's argument belongs to the command.
    const command = text[from] === "{" && /\\[a-zA-Z]+\*?$/.exec(text.slice(0, from));
    if (command) {
      from = command.index;
      changed = true;
    }
  }
  return { from, to };
}

function placeComments(input: ExportInput, problems: string[]) {
  const threads = input.comments.filter(thread => !thread.resolved);
  /** Highlights per passage, as offsets into its text. */
  const marks = input.passages.map(() => [] as { from: number; to: number; ids: number[] }[]);
  const placed: CommentThread[] = [];
  const handled = new Set<CommentThread>();
  for (const path of new Set(input.passages.map(p => p.path))) {
    const source = input.texts[path] ?? "";
    for (const found of reviewPassages(threads, path, source, true)) {
      const thread = threads.find(t => "thread:" + t.threadId === found.key)!;
      const index = input.passages.findIndex(p => p.path === path && p.from <= found.from && found.to <= p.to);
      if (index < 0) continue;
      const passage = input.passages[index];
      const from = found.from - passage.from, to = found.to - passage.from;
      // Blanked (hidden) or stale text is not part of the selection.
      if (passage.text.slice(from, to) !== source.slice(found.from, found.to)) continue;
      handled.add(thread);
      marks[index].push({ ...widen(passage.text, from, to, atoms(passage.text)), ids: [placed.push(thread) - 1] });
    }
  }
  let elsewhere = 0;
  for (const thread of threads) {
    if (handled.has(thread)) continue;
    const inside = input.passages.some(p => p.path === thread.path && thread.line >= p.line
      && thread.line <= p.line + p.text.replace(/\n$/, "").split("\n").length - 1);
    const found = reviewPassages([thread], thread.path, input.texts[thread.path] ?? "", true).length;
    if (inside && !found) {
      problems.push(`A comment by ${authorName(thread.messages[0]?.user ?? null)} at ${thread.path}, line ${thread.line}, could not be placed.`);
    } else elsewhere++;
  }
  if (elsewhere) problems.push(`${elsewhere} comment${elsewhere === 1 ? "" : "s"} outside the selected text left out.`);
  return { marks, placed };
}

function commentQuote(thread: CommentThread) {
  return thread.messages.map((message, i) => {
    const head = i ? `**${authorName(message.user)}**` : `**Reviewer comment** (${authorName(message.user)})`;
    return `${head}: ${message.content.trim()}`.replace(/^/gm, "> ");
  }).join("\n>\n");
}

/** Turns markers into `==highlights==`, each followed by its thread after the paragraph. */
function highlight(markdown: string, threads: CommentThread[]) {
  // A highlight starts after a heading's or item's prefix, not before it.
  const moved = markdown.replace(new RegExp(`${OPEN}(\\s*(?:#+ |[-*] |\\d+\\. |> )+)`, "g"), `$1${OPEN}`);
  let open = false;
  return moved.split(/\n{2,}/).map(block => {
    const ids = [...block.matchAll(new RegExp(`${CLOSE}([\\d,]+)${CLOSE_END}`, "g"))].flatMap(m => m[1].split(",").map(Number));
    const reopen = open ? "==" : "";
    for (const [mark] of block.matchAll(new RegExp(`${OPEN}|${CLOSE}`, "g"))) open = mark === OPEN;
    const text = reopen + block.replaceAll(OPEN, "==").replace(new RegExp(`${CLOSE}[\\d,]+${CLOSE_END}`, "g"), "==") + (open ? "==" : "");
    return [text, ...ids.map(id => commentQuote(threads[id]))].join("\n\n");
  }).join("\n\n");
}

// ---------------------------------------------------------------------------
// Conversion
// ---------------------------------------------------------------------------

const tidy = (text: string) => text.replace(/[ \t]+/g, " ").replace(/ ?\n ?/g, "\n").replace(/\n{3,}/g, "\n\n").trim();

class Converter {
  private kept: string[] = [];
  private footnotes: string[] = [];
  private images = new Map<string, string>();
  private names = new Set<string>();
  private unnumbered = 0;
  private numbers: (string | null)[] = [];
  private emitted = new Set<number>();
  /** Keys referred to by selected text. */
  private referred = new Set<string>();
  private collecting = true;
  readonly figures: Figure[] = [];
  private aux: ReturnType<typeof parseAux>;
  private kinds = new Map<string, string>();
  private source: ReturnType<typeof documentFigures>;
  private files: Set<string>;
  minLevel = 6;

  constructor(private input: ExportInput, private problems: string[]) {
    this.aux = parseAux(input.aux);
    this.files = new Set(input.files);
    for (const [path, text] of Object.entries(input.texts)) {
      for (const label of parseReferences(path, text).labels) this.kinds.set(label.key, label.kind);
    }
    this.source = documentFigures(input.main, input.texts);
    this.numberFigures();
  }

  get sourceFigures() {
    return this.source.figures;
  }

  private numberFigures() {
    const labelled = this.source.figures.map(f => f.caption === null ? undefined
      : f.labels.map(key => this.aux.get(key)?.number).find(Boolean));
    let count = 0;
    const counted = this.source.figures.map(f => f.caption === null ? null : String(++count));
    const trusted = labelled.every((number, i) => !number || number === counted[i]);
    this.numbers = labelled.map((number, i) => number ?? (trusted ? counted[i] : null));
    if (!trusted && labelled.some((number, i) => !number && counted[i])) {
      this.problems.push("Some figures have no certain number. Label them and recompile.");
    }
  }

  /** Protects a finished block. A highlight inside it moves around the whole block. */
  keep(block: string) {
    const closing = new RegExp(`${CLOSE}([\\d,]+)${CLOSE_END}`, "g");
    const ids = [...block.matchAll(closing)].map(m => m[1]);
    const open = block.includes(OPEN) ? OPEN : "";
    const clean = block.replaceAll(OPEN, "").replace(closing, "");
    return open + KEPT + (this.kept.push(clean) - 1) + KEPT_END + (ids.length ? CLOSE + ids.join(",") + CLOSE_END : "");
  }

  private block(text: string) {
    return `\n\n${this.keep(text)}\n\n`;
  }

  private reference(command: string, key: string) {
    if (this.collecting) this.referred.add(key);
    const found = this.aux.get(key);
    const value = command === "pageref" ? found?.page : found?.number;
    if (!value) {
      const problem = `Unresolved reference: ${key}`;
      if (!this.problems.includes(problem)) this.problems.push(problem);
      return `[ref: ${key}]`;
    }
    const kind = this.kinds.get(key);
    const number = kind === "equation" && command !== "ref" && command !== "pageref" ? `(${value})` : value;
    if (command === "eqref") return `(${value})`;
    if (command !== "autoref" && command !== "cref" && command !== "Cref") return number;
    const short: Record<string, string> = { figure: "fig.", equation: "eq.", table: "table", section: "section" };
    const long: Record<string, string> = { figure: "Figure", equation: "Equation", table: "Table", section: "Section" };
    const word = kind ? (command === "cref" ? short : long)[kind] : undefined;
    return word ? `${word} ${number}` : number;
  }

  private imagePath(file: string) {
    const name = file.replace(/"/g, "");
    const main = dirname(this.input.main);
    const extension = /\.(png|jpe?g|pdf|svg|eps)$/i.exec(name);
    for (const dir of [main, ...this.source.graphicsPaths.map(d => joinPath(main, d))]) {
      const names = extension ? [name] : ["png", "pdf", "jpg", "jpeg"].map(e => `${name}.${e}`);
      const found = names.map(n => joinPath(dir, n)).find(p => this.files.has(p));
      if (found) return found;
    }
    return null;
  }

  /** The export name for an image, or null if it cannot be exported. */
  private image(image: Image, number: string | null, suffix: string, referenced: boolean) {
    if (/\.(svg|eps)$/i.test(image.file)) {
      this.problems.push(`${image.file}: SVG and EPS images cannot be exported.`);
      return null;
    }
    const path = this.imagePath(image.file);
    if (!path) {
      this.problems.push(`${image.file}: image not found.`);
      return null;
    }
    if (image.trimmed) this.problems.push(`${image.file}: trim and clip are not applied.`);
    const extension = /\.(png|jpe?g)$/i.exec(path)?.[1].toLowerCase() ?? "png";
    const page = /\.pdf$/i.test(path) ? image.page : 1;
    const key = `${path}#${page}`;
    const known = this.images.get(key);
    if (known) return known;
    const stem = number
      ? `Figure_${number.replace(/[^A-Za-z0-9._-]/g, "-")}${suffix}`
      : `Figure_unnumbered_${++this.unnumbered}`;
    let name = `${stem}.${extension}`;
    for (let n = 2; this.names.has(name.toLowerCase()); n++) name = `${stem}_${n}.${extension}`;
    this.names.add(name.toLowerCase());
    this.images.set(key, name);
    this.figures.push({ path, page, name, number, referenced });
    return name;
  }

  private imageLine(image: Image, number: string | null, index: number, count: number, referenced: boolean) {
    const suffix = count > 1 ? String.fromCharCode(97 + (index % 26)) : "";
    const name = this.image(image, number, suffix, referenced);
    const label = number ? ` ${number}${suffix}` : "";
    return this.block(name ? `![Figure${label}](${name})` : `[Figure${label} not exported: ${image.file}]`);
  }

  private captionLine(kind: string, number: string | null | undefined, caption: string) {
    return `\n\n**${kind}${number ? ` ${number}` : ""}.** ${tidy(this.convert(caption))}\n\n`;
  }

  private figure(body: string, index: number | null) {
    const number = index === null ? null : this.numbers[index];
    if (index !== null) this.emitted.add(index);
    const parsed = sourceFigure("", 0, body);
    const own = outer(body);
    const at = /\\caption(?![a-zA-Z*])/.exec(own);
    let rest = body;
    if (at && parsed.caption !== null) {
      // Remove the figure's own caption; it goes below the images.
      const whole = own.slice(at.index, group(own, option(own, at.index + at[0].length)?.end ?? at.index + at[0].length)!.end);
      rest = rest.replace(whole, "");
    }
    let count = 0;
    let out = "";
    let done = 0;
    for (const match of rest.matchAll(GRAPHICS_RE)) {
      const image = graphics(rest, match.index + match[0].length);
      if (!image) continue;
      out += rest.slice(done, match.index) + this.imageLine(image, number, count++, parsed.images.length, false);
      done = image.end;
    }
    const text = this.convert(out + rest.slice(done));
    return `\n\n${text}\n\n` + (parsed.caption === null ? "" : this.captionLine("Figure", number, parsed.caption));
  }

  /** Figures that selected text refers to but does not contain: image and caption only. */
  referencedFigures() {
    this.collecting = false;
    let out = "";
    this.source.figures.forEach((figure, index) => {
      if (this.emitted.has(index) || ![...figure.labels, ...figure.subLabels].some(k => this.referred.has(k))) return;
      const number = this.numbers[index];
      figure.images.forEach((image, i) => out += this.imageLine(image, number, i, figure.images.length, true));
      if (figure.caption !== null) out += this.captionLine("Figure", number, figure.caption);
    });
    return out;
  }

  private table(name: string, whole: string) {
    let body = whole;
    let caption: string | null = null;
    const at = /\\caption\*?(?![a-zA-Z])/.exec(body);
    if (at) {
      const found = group(body, option(body, at.index + at[0].length)?.end ?? at.index + at[0].length);
      if (found) {
        caption = found.value;
        body = body.slice(0, at.index) + body.slice(found.end);
      }
    }
    const number = [...body.matchAll(/\\label\s*\{([^{}]*)\}/g)].map(m => this.aux.get(m[1])?.number).find(Boolean);
    body = body.replace(/\\label\s*\{[^{}]*\}|\\centering(?![a-zA-Z])/g, "").replace(/\n\s*\n/g, "\n");
    const kind = name.startsWith("tab") || name.startsWith("side") || name === "longtable" ? "Table" : name;
    return this.block("```latex\n" + body.trim() + "\n```") + (caption === null ? "" : this.captionLine(kind, number, caption));
  }

  private math(env: string | null, body: string) {
    const tag = (row: string) => {
      const number = [...row.matchAll(/\\label\s*\{([^{}]*)\}/g)].map(m => this.aux.get(m[1])?.number).find(Boolean);
      const text = row.replace(/\\label\s*\{[^{}]*\}/g, "").replace(/\\(nonumber|notag)(?![a-zA-Z])/g, "").trim();
      return number && !env?.endsWith("*") ? `${text} \\tag{${number}}` : text;
    };
    for (const match of body.matchAll(/\\(eqref|ref)\s*\{([^{}]*)\}/g)) this.reference(match[1], match[2]);
    body = body.replace(/\\(eqref|ref)\s*\{([^{}]*)\}/g, (_, command, key) => `\\text{${this.reference(command, key)}}`);
    const base = env?.replace("*", "") ?? "";
    let inner: string;
    if (["align", "alignat", "flalign", "gather", "eqnarray"].includes(base)) {
      const name = base === "eqnarray" ? "align" : base;
      const argument = base === "alignat" ? group(body, 0) : null;
      const rows = body.slice(argument?.end ?? 0).split(/\\\\/).map(tag).filter(Boolean);
      inner = `\\begin{${name}*}${argument ? `{${argument.value}}` : ""}\n${rows.join(" \\\\\n")}\n\\end{${name}*}`;
    } else if (base === "multline") {
      inner = `\\begin{multline*}\n${tag(body)}\n\\end{multline*}`;
    } else inner = tag(body);
    return this.block(`$$\n${inner.replace(/\n\s*\n/g, "\n")}\n$$`);
  }

  private list(name: string, body: string) {
    const items: { label: string | null; text: string }[] = [];
    const re = /\\begin\s*\{[^{}]*\}|\\end\s*\{[^{}]*\}|\\item(?![a-zA-Z])|\\\\|\\./g;
    let depth = 0, start = 0, lead = "", label: string | null = null, first = true;
    const push = (end: number) => {
      const text = body.slice(start, end);
      if (first) lead = text;
      else items.push({ label, text });
      first = false;
    };
    for (let match; (match = re.exec(body));) {
      if (match[0].startsWith("\\begin")) depth++;
      else if (match[0].startsWith("\\end")) depth--;
      else if (match[0] === "\\item" && !depth) {
        push(match.index);
        const found = option(body, re.lastIndex);
        label = found?.value ?? null;
        start = found?.end ?? re.lastIndex;
      }
    }
    push(body.length);
    // `[noitemsep]` and similar settings are layout, not text.
    const settings = option(lead, 0);
    if (settings) lead = lead.slice(settings.end);
    const lines = items.map((item, i) => {
      const marker = name === "enumerate" ? `${i + 1}. ` : "- ";
      const title = item.label === null ? "" : `**${tidy(this.convert(item.label))}** `;
      const text = title + tidy(this.convert(item.text)).replace(/\n{2,}/g, "\n");
      return marker + text.trim().replace(/\n/g, "\n" + INDENT.repeat(marker.length));
    });
    return `\n\n${tidy(this.convert(lead))}\n\n${lines.join("\n")}\n\n`;
  }

  private begin(src: string, name: string, from: number, figure: number | null): { out: string; end: number } | null {
    const found = environment(src, name, from);
    if (!found) return null;
    let { body } = found;
    const { end } = found;
    const done = (out: string) => ({ out, end });
    if (MATH_ENVS.test(name)) {
      return done(name === "math" ? this.keep(`$${body.trim()}$`) : this.math(name, body));
    }
    if (FIGURE_ENVS.test(name)) {
      let skip = 0;
      // Placement, and wrapfigure's side and width.
      for (let next; (next = option(body, skip) ?? (name === "wrapfigure" && body[skip] === "{" ? group(body, skip) : null));) skip = next.end;
      return done(this.figure(body.slice(skip), figure));
    }
    if (FENCED_ENVS.test(name)) {
      let skip = option(body, 0)?.end ?? 0;
      let language = "";
      if (name === "minted") {
        const argument = group(body, skip);
        language = argument?.value ?? "";
        skip = argument?.end ?? skip;
      }
      return done(this.block("```" + language + "\n" + body.slice(skip).replace(/^\n|\n\s*$/g, "") + "\n```"));
    }
    if (TABLE_ENVS.test(name)) {
      if (name.startsWith("tabular") || name === "longtable") return done(this.table(name, `\\begin{${name}}${body}\\end{${name}}`));
      body = body.slice(option(body, 0)?.end ?? 0);
      return done(this.table(name, body));
    }
    if (/^(tikzpicture|pgfpicture|tikzcd|forest|algorithmic)$/.test(name)) {
      return done(this.block(`\`\`\`latex\n\\begin{${name}}${body}\\end{${name}}\n\`\`\``));
    }
    if (name === "itemize" || name === "enumerate" || name === "description") return done(this.list(name, body));
    if (name === "quote" || name === "quotation" || name === "verse") {
      const quoted = tidy(this.convert(body)).replace(/^/gm, "> ");
      return done(`\n\n${quoted}\n\n`);
    }
    if (/^(document|abstract|center|appendices|flushleft|flushright)$/.test(name)) return done(`\n\n${this.convert(body)}\n\n`);
    if (/^(subfigure|subtable|minipage)$/.test(name)) {
      let skip = 0;
      for (let next; (next = option(body, skip));) skip = next.end;
      skip = group(body, skip)?.end ?? skip;
      return done(`\n\n${this.convert(body.slice(skip))}\n\n`);
    }
    // Unknown environments stay, around converted content.
    let skip = 0;
    for (let next; (next = option(body, skip) ?? (body[skip] === "{" ? group(body, skip) : null));) skip = next.end;
    return done(`\n\n\\begin{${name}}${body.slice(0, skip)}\n${tidy(this.convert(body.slice(skip)))}\n\\end{${name}}\n\n`);
  }

  private citation(src: string, at: number) {
    const notes: string[] = [];
    let end = at;
    for (let found; (found = option(src, end)); end = found.end) notes.push(found.value);
    const keys = group(src, end);
    if (!keys) return null;
    const [pre, post] = notes.length > 1 ? notes : ["", notes[0] ?? ""];
    const list = keys.value.split(",").map(k => "@" + k.trim()).join("; ");
    const note = (text: string) => this.restore(tidy(this.convert(text)));
    return { out: this.keep(`[${pre ? note(pre) + " " : ""}${list}${post ? ", " + note(post) : ""}]`), end: keys.end };
  }

  private command(src: string, at: number, figure: number | null): { out: string; end: number } {
    const match = /^\\([a-zA-Z]+)(\*?)/.exec(src.slice(at, at + 60));
    if (!match) {
      const next = src[at + 1] ?? "";
      const end = at + 2;
      if (next === "\\") return { out: "\n", end: option(src, end)?.end ?? end };
      if ("%&#_{}$".includes(next)) return { out: next, end };
      if (" ,;:\n".includes(next)) return { out: " ", end };
      if (next === "!" || next === "-" || next === "/") return { out: "", end };
      if (next === "(" || next === "[") {
        const close = src.indexOf(next === "(" ? "\\)" : "\\]", end);
        if (close >= 0) {
          const body = src.slice(end, close);
          return { out: next === "(" ? this.keep(`$${body.trim()}$`) : this.math(null, body), end: close + 2 };
        }
      }
      // Accents and the like.
      return { out: "\\" + next, end };
    }
    const [token, name, star] = match;
    const end = at + token.length;
    const verbatim = () => {
      let stop = end;
      for (let next; src[stop] === "[" || src[stop] === "{";) {
        next = src[stop] === "[" ? option(src, stop) : group(src, stop);
        if (!next) break;
        stop = next.end;
      }
      const raw = src.slice(at, stop);
      // Figures referred to from inside unconverted markup are still needed.
      for (const found of this.collecting ? raw.matchAll(/\\[a-zA-Z]*ref\*?\s*\{([^{}]*)\}/g) : []) {
        for (const key of found[1].split(",")) this.referred.add(key.trim());
      }
      return { out: this.keep(raw), end: stop };
    };
    const argument = () => group(src, option(src, end)?.end ?? end);
    if (name === "begin") {
      const env = group(src, end);
      return (env && this.begin(src, env.value, env.end, figure)) || verbatim();
    }
    if (name in HEADINGS) {
      const title = argument();
      if (!title) return verbatim();
      const hashes = "#".repeat(Math.min(6, 1 + HEADINGS[name] - this.minLevel));
      return { out: `\n\n${hashes} ${tidy(this.convert(title.value)).replace(/\n/g, " ")}\n\n`, end: title.end };
    }
    if (name === "textbf" || name === "textit" || name === "emph" || name === "textsl") {
      const arg = group(src, end);
      if (!arg) return verbatim();
      const mark = name === "textbf" ? "**" : "*";
      const [, lead, text, tail] = /^(\s*)([\s\S]*?)(\s*)$/.exec(this.convert(arg.value))!;
      return { out: text ? lead + mark + text + mark + tail : lead + tail, end: arg.end };
    }
    if (name === "texttt") {
      const arg = group(src, end);
      if (!arg) return verbatim();
      return { out: this.keep("`" + arg.value.replace(/\\([%&#_{}$])/g, "$1") + "`"), end: arg.end };
    }
    if (name === "footnote") {
      const arg = argument();
      if (!arg) return verbatim();
      const n = this.footnotes.push("");
      this.footnotes[n - 1] = tidy(this.convert(arg.value));
      return { out: `[^${n}]`, end: arg.end };
    }
    if (name === "href" || name === "url") {
      const url = group(src, end);
      if (!url) return verbatim();
      const address = url.value.replace(/\\([%&#_{}$~])/g, "$1");
      if (name === "url") return { out: this.keep(`<${address}>`), end: url.end };
      const text = group(src, url.end);
      if (!text) return verbatim();
      return { out: `[${tidy(this.convert(text.value))}](${this.keep(address)})`, end: text.end };
    }
    if (CITE_RE.test(name)) return this.citation(src, end) ?? verbatim();
    if (REF_RE.test(name)) {
      const arg = group(src, end);
      if (!arg) return verbatim();
      return { out: this.keep(arg.value.split(",").map(k => this.reference(name, k.trim())).join(", ")), end: arg.end };
    }
    if (name === "includegraphics") {
      const image = graphics(src, end);
      return image ? { out: this.imageLine(image, null, 0, 1, false), end: image.end } : verbatim();
    }
    if (name === "caption") {
      const arg = argument();
      return arg ? { out: `\n\n${this.convert(arg.value)}\n\n`, end: arg.end } : verbatim();
    }
    if (name === "subfloat" || name === "subfigure" || name === "subcaptionbox") {
      const first = name === "subcaptionbox" ? group(src, end) : option(src, end);
      const content = group(src, option(src, first?.end ?? end)?.end ?? first?.end ?? end);
      if (!content) return verbatim();
      const text = this.convert(content.value) + (first ? `\n\n${this.convert(first.value)}` : "");
      return { out: `\n\n${text}\n\n`, end: content.end };
    }
    if (name === "verb") {
      const close = src.indexOf(src[end], end + 1);
      return close < 0 ? verbatim() : { out: this.keep("`" + src.slice(end + 1, close) + "`"), end: close + 1 };
    }
    if (SILENT.has(name)) {
      let stop = end;
      if (name === "label" || name === "vspace" || name === "hspace") stop = group(src, end)?.end ?? end;
      return { out: "", end: stop };
    }
    if (name === "resizebox" || name === "scalebox") {
      let content = group(src, end);
      for (let skip = name === "resizebox" ? 2 : 1; content && skip; skip--) content = group(src, option(src, content.end)?.end ?? content.end);
      return content ? { out: this.convert(content.value), end: content.end } : verbatim();
    }
    if (name === "par") return { out: "\n\n", end };
    if (name in WORDS && !star) return { out: WORDS[name], end: src.startsWith("{}", end) ? end + 2 : end };
    return verbatim();
  }

  convert(src: string): string {
    let out = "";
    let figure: number | null = null;
    const quotes: Record<string, string> = { "``": "“", "''": "”", "`": "‘", "---": "—", "--": "–" };
    for (let i = 0; i < src.length;) {
      const c = src[i];
      if (c === "\\") {
        const found = this.command(src, i, figure);
        // A marker belongs to the environment right after it only.
        figure = null;
        out += found.out;
        i = found.end;
        // A line holding only markup that prints nothing must not become a paragraph break.
        if (!found.out && /(^|\n)[ \t]*$/.test(out) && /^[ \t]*\n/.test(src.slice(i))) {
          i = src.indexOf("\n", i) + 1;
        }
      } else if (c === "$") {
        const display = src[i + 1] === "$";
        const re = display ? /(?<!\\)\$\$/g : /(?<!\\)\$/g;
        re.lastIndex = i + (display ? 2 : 1);
        const close = re.exec(src);
        if (!close) {
          out += c;
          i++;
          continue;
        }
        const body = src.slice(i + (display ? 2 : 1), close.index);
        out += display ? this.math(null, body) : this.keep(`$${body}$`);
        i = re.lastIndex;
      } else if (c === FIGURE) {
        const close = src.indexOf(FIGURE_END, i);
        figure = Number(src.slice(i + 1, close));
        i = close + 1;
      } else if (c === "{" || c === "}") {
        i++;
      } else if (c === "~") {
        out += " ";
        i++;
      } else {
        const long = /^(``|''|---|--|`)/.exec(src.slice(i, i + 3))?.[0];
        out += long ? quotes[long] : c;
        i += long?.length ?? 1;
      }
    }
    return out;
  }

  /** Puts protected blocks back, indented like the line they sit on. */
  restore(text: string): string {
    const re = new RegExp(`^(.*?)${KEPT}(\\d+)${KEPT_END}`, "m");
    for (let match; (match = re.exec(text));) {
      const [whole, before, index] = match;
      const prefix = new RegExp(`^(?:${INDENT}|> )*`).exec(before)![0];
      const block = this.kept[Number(index)].replace(/\n/g, "\n" + prefix);
      text = text.slice(0, match.index) + before + block + text.slice(match.index + whole.length);
    }
    return text;
  }

  finish(body: string, threads: CommentThread[]) {
    const notes = this.footnotes.map((note, i) => `[^${i + 1}]: ${note.replace(/\n+/g, " ")}`).join("\n");
    const text = highlight(tidy(body), threads);
    return this.restore([text, notes].filter(Boolean).join("\n\n")).replaceAll(INDENT, " ") + "\n";
  }
}

export function toMarkdown(input: ExportInput) {
  const problems: string[] = [];
  const converter = new Converter(input, problems);
  const { marks, placed } = placeComments(input, problems);

  const sections: { id: string; text: string }[] = [];
  input.passages.forEach((passage, index) => {
    // Insert markers from the end, so earlier offsets stay valid.
    const inserts: [number, string][] = [];
    const merged: { from: number; to: number; ids: number[] }[] = [];
    for (const mark of marks[index].sort((a, b) => a.from - b.from)) {
      const last = merged.at(-1);
      if (last && mark.from <= last.to) {
        last.to = Math.max(last.to, mark.to);
        last.ids.push(...mark.ids);
      } else merged.push(mark);
    }
    for (const mark of merged) inserts.push([mark.from, OPEN], [mark.to, CLOSE + mark.ids.join(",") + CLOSE_END]);
    converter.sourceFigures.forEach((figure, i) => {
      if (figure.path === passage.path && figure.from >= passage.from && figure.from < passage.to) {
        inserts.push([figure.from - passage.from, FIGURE + i + FIGURE_END]);
      }
    });
    let text = passage.text;
    for (const [at, marker] of inserts.sort((a, b) => b[0] - a[0])) text = text.slice(0, at) + marker + text.slice(at);
    // Lines that were blanked entirely (comments) are dropped, not turned into paragraph breaks.
    const lines = (input.texts[passage.path] ?? "").slice(passage.from, passage.to).split("\n");
    text = text.split("\n").filter((line, i) => line.trim() || !lines[i]?.trim()).join("\n");
    const last = sections.at(-1);
    if (last?.id === passage.section) last.text += "\n" + text;
    else sections.push({ id: passage.section, text });
  });

  for (const { text } of sections) {
    for (const match of text.matchAll(HEADING_RE)) converter.minLevel = Math.min(converter.minLevel, HEADINGS[match[1]]);
  }
  let body = sections.map(section => converter.convert(section.text)).join("\n\n");
  body += converter.referencedFigures();
  const markdown = converter.finish(body, placed);
  return { markdown, figures: converter.figures, problems: [...new Set(problems)] };
}
