import { describe, expect, it } from "vitest";
import {
  cellProblem, deleteColumn, deleteRow, escapeLatex, findTabular, insertColumn, insertRow,
  moveColumn, moveRow, parseTabular, parseTsv, tabularSource, withLines, type Table,
} from "./table";

const canonical = String.raw`\begin{tabular}{lcr}
	\toprule
	Name & Count & Share \\
	\midrule
	Ash & 3 & 5\% \\
	\bottomrule
\end{tabular}`;

function parsed(source: string): Table {
  const result = parseTabular(source);
  if ("reason" in result) throw new Error(result.reason);
  return result.table;
}
const wrap = (body: string, spec = "ll") => `\\begin{tabular}{${spec}}\n${body}\n\\end{tabular}`;

describe("round trip", () => {
  it("keeps a canonical booktabs table byte for byte", () => {
    expect(tabularSource(parsed(canonical), "")).toBe(canonical);
  });

  it("only changes whitespace in a messy table", () => {
    const messy = "\\begin{tabular} { | l  c| }\\hline a&b\\\\\\hline\n\n c   &  two\nwords \\end{tabular}";
    const table = parsed(messy);
    expect(table).toEqual({ align: ["l", "c"], bars: [1, 0, 1], rows: [["a", "b"], ["c", "two words"]], rules: [["\\hline"], ["\\hline"], []] });
    expect(tabularSource(table, "  ")).toBe("\\begin{tabular}{|lc|}\n  \t\\hline\n  \ta & b \\\\\n  \t\\hline\n  \tc & two words \\\\\n  \\end{tabular}");
  });

  it("keeps escapes, groups, maths and control spaces", () => {
    const cells = ["\\&", "{a & b}", "$x_1$", "5\\%", "end\\ ", "\\makecell{a\\\\b}"];
    const source = wrap(cells.join(" & ") + " \\\\", "llllll");
    expect(parsed(source).rows[0]).toEqual(cells);
    expect(parsed(tabularSource(parsed(source), "")).rows[0]).toEqual(cells);
  });

  it("does not let a cell become a row option", () => {
    const table = parsed(wrap("a & b \\\\\nc & d \\\\"));
    table.rows[1][0] = "[1]";
    expect(parsed(tabularSource(table, "")).rows[1][0]).toBe("{}[1]");
  });
});

it.each([
  ["\\begin{tabular*}{5cm}{l}a\\end{tabular*}", "tabular*"],
  ["\\begin{tabularx}{5cm}{X}a\\end{tabularx}", "tabularx"],
  ["\\begin{longtable}{l}a\\end{longtable}", "longtable"],
  ["\\begin{array}{l}a\\end{array}", "array"],
  ["\\begin{tabular}[t]{l}a\\end{tabular}", "position"],
  ...["p{2cm}", "m{2cm}", "X", "S", "@{}l", "l!{x}", ">{\\bfseries}l", "*{2}{l}"].map(spec => [wrap("a", spec), "l, c and r"]),
  [wrap("\\multicolumn{2}{c}{a} \\\\"), "Merged"],
  [wrap("\\multirow{2}{*}{a} & b \\\\"), "Merged"],
  [wrap("a & b \\\\ \\cline{1-1}"), "Partial"],
  [wrap("a & b \\\\ \\cmidrule{1-1}"), "Partial"],
  [wrap("\\rowcolor{red} a & b \\\\"), "colours"],
  [wrap("a & b \\\\ \\addlinespace"), "spacing"],
  [wrap("a & b \\\\[2pt]"), "options"],
  [wrap("a & b \\\\*"), "options"],
  [wrap("a & b \\tabularnewline"), "row endings"],
  [wrap("\\toprule[1pt] a & b \\\\"), "Rules with options"],
  [wrap("a & \\hline b \\\\"), "middle of a row"],
  [wrap("a & b % note\n\\\\"), "comments"],
  [wrap("\\begin{x}a\\end{x} & b \\\\"), "nested"],
  [wrap("\\verb|a&b| & c \\\\"), "verbatim"],
  [wrap("{a & b \\\\"), "braces"],
  [wrap("a} & b \\\\"), "braces"],
  [wrap("a & b & c \\\\"), "more cells"],
  [wrap("a \\\\"), "fewer cells"],
  [wrap("{a\n\nb} & c \\\\"), "paragraph"],
  [wrap("a\\\\".repeat(201), "l"), "200 rows"],
  [wrap("a", "l".repeat(31)), "30 columns"],
  [wrap(""), "no rows"],
  ["\\begin{tabular}{l} a", "matching"],
])("refuses %s", (source, reason) => {
  expect(parseTabular(source)).toEqual({ reason: expect.stringContaining(reason) });
});

it("edits rows and columns without losing rules", () => {
  const table = parsed(canonical);
  insertRow(table, 2);
  expect(table.rules).toEqual([["\\toprule"], ["\\midrule"], [], ["\\bottomrule"]]);
  deleteRow(table, 2);
  deleteRow(table, 1);
  expect(table.rules).toEqual([["\\toprule"], ["\\midrule", "\\bottomrule"]]);
  deleteRow(table, 0);
  expect(table.rows.length).toBe(1);

  const grid = parsed(wrap("a & b \\\\", "|l|l|"));
  insertColumn(grid, 2);
  expect(grid.bars).toEqual([1, 1, 1, 1]);
  deleteColumn(grid, 0);
  expect([grid.bars, grid.rows]).toEqual([[1, 1, 1], [["b", ""]]]);
});

it("moves cells and alignment between lines that stay put", () => {
  const table = parsed(canonical);
  moveRow(table, 1, -1);
  expect(table.rows[0][0]).toBe("Ash");
  expect(table.rules).toEqual(parsed(canonical).rules);
  moveColumn(table, 2, -1);
  expect([table.align, table.rows[0]]).toEqual([["l", "r", "c"], ["Ash", "5\\%", "3"]]);
  const before = tabularSource(table, "");
  moveRow(table, 0, -1);
  moveRow(table, 1, 1);
  moveColumn(table, 0, -1);
  moveColumn(table, 2, 1);
  expect(tabularSource(table, "")).toBe(before);
});

it("applies a line style", () => {
  const table = withLines(parsed(wrap("a & b \\\\\nc & d \\\\\ne & f \\\\", "|ll|")), "booktabs");
  expect(table.rules).toEqual([["\\toprule"], ["\\midrule"], [], ["\\bottomrule"]]);
  expect(table.bars).toEqual([0, 0, 0]);
});

it("flags typed cells that would escape the cell", () => {
  for (const cell of ["", "x^2", "{a & b}", "a\\ ", "\\textbf{x}", "[1]"]) expect(cellProblem(cell)).toBe("");
  for (const cell of ["a & b", "50%", "a \\\\ b", "\\hline", "{", "a\\"]) expect(cellProblem(cell)).not.toBe("");
});

it("says what to do about a cell", () => {
  expect(["a & b", "50%", "{", "a \\\\ b"].map(cellProblem))
    .toEqual(["Write & as \\&.", "Write % as \\%.", "Balance the braces.", "Leave out row endings and rules."]);
});

it("reads spreadsheet text", () => {
  expect(parseTsv("\"two\nlines\"\t\"say \"\"hi\"\"\"\r\nplain\n")).toEqual([["two lines", "say \"hi\""], ["plain", ""]]);
  expect(parseTsv("a \"b\"\t\"c\" d\t\"open")).toEqual([["a \"b\"", "\"c\" d", "\"open"]]);
  expect(parseTsv("\t\n\n")).toEqual([["", ""], ["", ""]]);
  expect(parseTsv("50% & up_1").flat().map(escapeLatex)).toEqual(["50\\% \\& up\\_1"]);
  expect(escapeLatex("\\{~^}$#")).toBe("\\textbackslash{}\\{\\textasciitilde{}\\textasciicircum{}\\}\\$\\#");
});

it("finds the table around the caret", () => {
  const one = wrap("a & b \\\\");
  const text = `x\n${one}${one}\ny`;
  expect(findTabular(text, 2)).toEqual({ from: 2, to: 2 + one.length });
  expect(findTabular(text, 2 + one.length * 2)).toEqual({ from: 2 + one.length, to: 2 + one.length * 2 });
  expect(findTabular(text, 0)).toBeNull();
  expect(findTabular("% \\begin{tabular}{l}\n% a\n% \\end{tabular}", 22)).toBeNull();
  const nested = wrap(one + " & b \\\\");
  expect(findTabular(nested, nested.indexOf("a &"))).toEqual({ from: nested.indexOf("\\begin", 1), to: nested.indexOf("\\end") + "\\end{tabular}".length });
  expect(findTabular(nested, nested.length)).toEqual({ from: 0, to: nested.length });
});
