// Simple `tabular` environments as a grid. Anything that can't be written back exactly is refused.
import { readGroup } from "./latex";
import { visible } from "./references";

export type Align = "l" | "c" | "r";
export interface Table {
  align: Align[];
  /** `|` count before each column and after the last: length align.length + 1. */
  bars: number[];
  /** Raw LaTeX, trimmed. */
  rows: string[][];
  /** Commands before each row and after the last: length rows.length + 1. */
  rules: string[][];
}

export const MAX_ROWS = 200;
export const MAX_COLUMNS = 30;

const DELIMITER = /\\\\|\\(begin|end)\s*\{(tabular\*?|tabularx|longtable|array)\}/g;

/** The innermost table environment around `pos`, including either delimiter. */
export function findTabular(text: string, pos: number): { from: number; to: number } | null {
  const open: { name: string; from: number }[] = [];
  for (const match of visible(text).matchAll(DELIMITER)) {
    const [token, boundary, name] = match;
    if (boundary === "begin") open.push({ name, from: match.index });
    if (boundary !== "end") continue;
    const at = open.map(frame => frame.name).lastIndexOf(name);
    if (at < 0) continue;
    const { from } = open.splice(at)[0];
    const to = match.index + token.length;
    if (from <= pos && pos <= to) return { from, to };
  }
  // An unclosed table still gets an explanation rather than a second table inside it.
  const frame = open.reverse().find(frame => frame.from <= pos);
  return frame ? { from: frame.from, to: text.length } : null;
}

const RULES = new Set(["\\hline", "\\toprule", "\\midrule", "\\bottomrule"]);
const PRESERVE = "This table uses formatting the editor can’t preserve.";
const refused: [string[], string][] = [
  [["multicolumn", "multirow"], "Merged cells can’t be edited."],
  [["cline", "cmidrule"], "Partial rules can’t be edited."],
  [["rowcolor"], "Row colours can’t be edited."],
  [["addlinespace"], "Extra row spacing can’t be edited."],
  [["tabularnewline", "cr", "crcr"], "Custom row endings can’t be edited."],
  [["specialrule", "morecmidrules", "hhline", "hdashline", "Xhline", "noalign", "arrayrulecolor"], "Custom rules can’t be edited."],
  [["begin", "end"], "Tables with nested environments can’t be edited."],
  [["verb", "Verb", "lstinline", "mintinline"], "Tables with verbatim text can’t be edited."],
];
const COMMANDS = new Map(refused.flatMap(([names, reason]) => names.map(name => ["\\" + name, reason] as const)));

/** Trims a cell, keeping the space of a trailing `\ `. */
function trimCell(cell: string) {
  const text = cell.replace(/^[ \t\r\n]+/, "");
  const end = text.replace(/[ \t\r\n]+$/, "");
  return end.length < text.length && /\\*$/.exec(end)![0].length % 2 ? end + " " : end;
}

/** Whitespace next to delimiters doesn't matter, and other runs equal one space. */
function normalise(source: string) {
  const header = source.replace(/^\\begin\{tabular\}\s*\{([^{}]*)\}/, (_, spec) => "\\begin{tabular}{" + spec.replace(/\s/g, "") + "}");
  const tokens = header.match(/\\(?:begin|end)\{tabular\}(?:\{[lcr|]*\})?|\\[a-zA-Z]+|\\[\s\S]|\s+|&|[^\\\s&]+|\\/g) ?? [];
  const delimiter = (token = "&") => token === "&" || token === "\\\\" || RULES.has(token) || /^\\(begin|end)\{tabular\}/.test(token);
  const kept = tokens.filter((token, i) => !/^\s+$/.test(token) || !(delimiter(tokens[i - 1]) || delimiter(tokens[i + 1])))
    .map(token => /^\s+$/.test(token) ? " " : /^\\\s$/.test(token) ? "\\ " : token);
  let last = kept.length - 2;
  while (RULES.has(kept[last])) last--;
  if (last > 0 && kept[last] !== "\\\\") kept.splice(-1, 0, "\\\\");
  return kept.join("");
}

export function parseTabular(source: string): { table: Table } | { reason: string } {
  const env = /^\\begin\s*\{([^{}]*)\}/.exec(source)?.[1];
  if (env !== "tabular") return { reason: `The ${env} environment can’t be edited, only tabular.` };
  const header = /^\\begin\{tabular\}\s*/.exec(source)?.[0];
  if (!header) return { reason: PRESERVE };
  if (source[header.length] === "[") return { reason: "Tables with a position argument can’t be edited." };
  const spec = readGroup(source, header.length);
  if (spec === null) return { reason: "The column specification is missing or unbalanced." };
  if (!/^[lcr|\s]*$/.test(spec) || !/[lcr]/.test(spec)) return { reason: "Only l, c and r columns can be edited." };
  if (!source.endsWith("\\end{tabular}")) return { reason: "The table has no matching \\end{tabular}." };

  const align: Align[] = [];
  const bars = [0];
  for (const char of spec) {
    if (char === "|") bars[bars.length - 1]++;
    else if (char === "l" || char === "c" || char === "r") {
      align.push(char);
      bars.push(0);
    }
  }
  if (align.length > MAX_COLUMNS) return { reason: `Tables over ${MAX_COLUMNS} columns can’t be edited.` };

  const body = source.slice(header.length + spec.length + 2, -"\\end{tabular}".length);
  const rows: string[][] = [];
  const rules: string[][] = [[]];
  let cells: string[] = [];
  let cell = "";
  let depth = 0;
  let paragraph = false;
  const endCell = () => {
    const text = trimCell(cell);
    paragraph ||= /\n[ \t\r]*\n/.test(text);
    cells.push(text.replace(/[ \t]*\r?\n[ \t\r\n]*/g, " "));
    cell = "";
  };
  const endRow = () => {
    endCell();
    rows.push(cells);
    rules.push([]);
    cells = [];
  };
  const optionFollows = (at: number, pattern: RegExp) => {
    pattern.lastIndex = at;
    return pattern.test(body);
  };

  for (const match of body.matchAll(/\\[a-zA-Z]+|\\[\s\S]|[{}&%]|[^\\{}&%]+|\\/g)) {
    const [token] = match;
    const end = match.index + token.length;
    const reason = COMMANDS.get(token);
    if (reason) return { reason };
    if (token === "%") return { reason: "Tables containing comments can’t be edited." };
    if (token === "\\\\" && optionFollows(end, /\s*[[*]/y)) return { reason: "Row endings with options can’t be edited." };
    if (token === "{") depth++;
    if (token === "}" && --depth < 0) break;
    if (!depth && token === "&") endCell();
    else if (!depth && token === "\\\\") endRow();
    else if (!depth && RULES.has(token)) {
      if (cells.length || cell.trim()) return { reason: "Rules in the middle of a row can’t be edited." };
      if (optionFollows(end, /\s*\[/y)) return { reason: "Rules with options can’t be edited." };
      rules[rules.length - 1].push(token);
      cell = "";
    } else cell += token;
  }
  if (depth) return { reason: "The table has unbalanced braces." };
  if (cells.length || cell.trim()) endRow();
  if (paragraph) return { reason: "Cells with paragraph breaks can’t be edited." };
  if (!rows.length) return { reason: "The table has no rows." };
  if (rows.length > MAX_ROWS) return { reason: `Tables over ${MAX_ROWS} rows can’t be edited.` };
  if (rows.some(row => row.length > align.length)) return { reason: "A row has more cells than there are columns." };
  if (rows.some(row => row.length < align.length)) return { reason: "A row has fewer cells than there are columns." };

  const table = { align, bars, rows, rules };
  return normalise(tabularSource(table, "")) === normalise(source) ? { table } : { reason: PRESERVE };
}

/** The first line isn't indented: it goes where the original `\begin` was. */
export function tabularSource({ align, bars, rows, rules }: Table, indent: string) {
  const spec = bars.map((count, i) => "|".repeat(count) + (align[i] ?? "")).join("");
  const inner = indent + "\t";
  const lines = ["\\begin{tabular}{" + spec + "}"];
  rows.forEach((row, i) => {
    lines.push(...rules[i].map(rule => inner + rule));
    const text = row.map(trimCell).join(" & ");
    // After a row end or rule, TeX would read a leading [ or * as its option.
    const guard = (i || rules[i].length) && /^[[*]/.test(text) ? "{}" : "";
    lines.push(inner + guard + text + " \\\\");
  });
  lines.push(...rules[rows.length].map(rule => inner + rule), indent + "\\end{tabular}");
  return lines.join("\n");
}

/** Why typed LaTeX would not stay inside its cell, or "" if it does. */
export function cellProblem(cell: string) {
  const result = parseTabular(tabularSource({ align: ["l"], bars: [0, 0], rows: [[cell]], rules: [[], []] }, ""));
  if ("reason" in result) return CELL_FIXES.find(([why]) => result.reason.includes(why))?.[1] ?? result.reason;
  const { rows, rules } = result.table;
  return rows.length === 1 && rows[0][0] === trimCell(cell) && !rules.flat().length
    ? "" : "Leave out row endings and rules.";
}

/** What to do about a typed cell, where the reason a whole table is refused would not say. */
const CELL_FIXES = [["more cells", "Write & as \\&."], ["comments", "Write % as \\%."], ["braces", "Balance the braces."]];

export type Lines = "keep" | "booktabs" | "grid" | "none";

export function withLines(table: Table, lines: Lines): Table {
  if (lines === "keep") return table;
  const last = table.rows.length;
  const rules = Array.from({ length: last + 1 }, (_, i) => {
    if (lines === "grid") return ["\\hline"];
    if (lines === "none") return [];
    return i === 0 ? ["\\toprule"] : i === last ? ["\\bottomrule"] : i === 1 ? ["\\midrule"] : [];
  });
  return { ...table, rules, bars: table.bars.map(() => lines === "grid" ? 1 : 0) };
}

export function insertRow(table: Table, at: number) {
  // Keep a rule below the last row at the bottom.
  table.rules.splice(at === table.rows.length ? at : at + 1, 0, []);
  table.rows.splice(at, 0, table.align.map(() => ""));
}

export function deleteRow(table: Table, at: number) {
  if (table.rows.length === 1) return;
  const above = table.rules[at];
  table.rules.splice(at, 2, [...above, ...table.rules[at + 1].filter(rule => !above.includes(rule))]);
  table.rows.splice(at, 1);
}

export function insertColumn(table: Table, at: number) {
  const { align, bars, rows } = table;
  const inner = align.length > 1 ? bars[1] : Math.min(bars[0], bars[1]);
  bars.splice(at === align.length ? at : at + 1, 0, inner);
  align.splice(at, 0, "l");
  for (const row of rows) row.splice(at, 0, "");
}

export function deleteColumn(table: Table, at: number) {
  const { align, bars, rows } = table;
  const last = align.length - 1;
  if (!last) return;
  const merged = at === 0 ? bars[0] : at === last ? bars[last + 1] : Math.max(bars[at], bars[at + 1]);
  bars.splice(at, 2, merged);
  align.splice(at, 1);
  for (const row of rows) row.splice(at, 1);
}

function swap<T>(list: T[], a: number, b: number) {
  [list[a], list[b]] = [list[b], list[a]];
}

/** Rules and bars are lines of the grid, so they stay where they are while the cells move. */
export function moveRow({ rows }: Table, at: number, by: -1 | 1) {
  if (rows[at + by]) swap(rows, at, at + by);
}

export function moveColumn({ align, rows }: Table, at: number, by: -1 | 1) {
  const to = at + by;
  if (to < 0 || to >= align.length) return;
  swap(align, at, to);
  for (const row of rows) swap(row, at, to);
}

/** Tab-separated text as spreadsheets copy it, padded to a rectangle. */
export function parseTsv(text: string): string[][] {
  const source = text.replace(/\r?\n$/, "");
  const quoted = /"((?:[^"]|"")*)"(?=\t|\r?\n|$)/y;
  const plain = /(?:(?!\r\n)[^\t\n])*/y;
  const rows: string[][] = [[]];
  let at = 0;
  for (;;) {
    quoted.lastIndex = plain.lastIndex = at;
    const match = quoted.exec(source);
    const value = match ? match[1].replace(/""/g, "\"") : plain.exec(source)![0];
    at = match ? quoted.lastIndex : plain.lastIndex;
    rows[rows.length - 1].push(value.replace(/\r?\n/g, " "));
    if (at >= source.length) break;
    if (source[at] !== "\t") rows.push([]);
    at += source[at] === "\r" ? 2 : 1;
  }
  const width = Math.max(...rows.map(row => row.length));
  return rows.map(row => [...row, ...Array<string>(width - row.length).fill("")]);
}

const ESCAPES: Record<string, string> = {
  "\\": "\\textbackslash{}", "~": "\\textasciitilde{}", "^": "\\textasciicircum{}",
};

export function escapeLatex(text: string) {
  return text.replace(/[\\{}$&#_%~^]/g, char => ESCAPES[char] ?? "\\" + char);
}
