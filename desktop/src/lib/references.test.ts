import { expect, it } from "vitest";
import { captionFor, loadsPackage, parseReferences } from "./references";

const parse = (text: string) => parseReferences("main.tex", text);

it("finds captions before and after their labels", () => {
  const { labels } = parse([
    "\\section{Results}\\label{sec:results}",
    "\\begin{figure}\\caption[Short]{A \\textbf{leaf}.}\\label{fig:a}\\end{figure}",
    "\\begin{table}\\label{tab:b}\\caption{Counts}\\end{table}",
    "\\begin{itemize}\\item\\label{item:c}\\end{itemize}",
    "\\begin{enumerate}[label=(a)]\\end{enumerate}",
    "\\begin{lstlisting}[label={lst:d}]",
    "\\label{hidden}",
    "\\end{lstlisting}",
  ].join("\n"));
  expect(labels.map(l => [l.key, l.kind, l.caption, l.line])).toEqual([
    ["sec:results", "section", "Results", 1],
    ["fig:a", "figure", "A leaf.", 2],
    ["tab:b", "table", "Counts", 3],
    ["item:c", "other", "", 4],
    ["lst:d", "other", "", 6],
  ]);
});

it("classes a label in align as an equation", () => {
  const [label] = parse("\\section{Maths}\n\\begin{align*}\n a &= b \\\\ \\label{eq:a}\n\\end{align*}").labels;
  expect([label.kind, label.caption]).toEqual(["equation", "a &= b \\\\"]);
});

it("splits starred and comma-list references into key spans", () => {
  const text = "\\ref*{a} \\cref{b, c} \\Cref{#1} \\eqref{\\x}";
  const { uses } = parse(text);
  expect(uses.map(u => u.key)).toEqual(["a", "b", "c"]);
  expect(uses.map(u => text.slice(u.from, u.to))).toEqual(["a", "b", "c"]);
});

it("ignores comments and verbatim without moving offsets", () => {
  const text = "% \\label{no}\n\\verb|\\ref{no}| 5\\% \\begin{verbatim}\n\\label{no}\n\\end{verbatim}\n\\label{ yes } \\ref{yes}";
  const { labels, uses } = parse(text);
  expect([...labels, ...uses].map(x => text.slice(x.from, x.to))).toEqual(["yes", "yes"]);
  expect(labels[0].line).toBe(5);
});

it("keeps duplicates from different files apart", () => {
  const labels = ["a.tex", "b.tex"].flatMap(path => parseReferences(path, "\\label{x}").labels);
  expect(labels.map(l => [l.key, l.path])).toEqual([["x", "a.tex"], ["x", "b.tex"]]);
});

it("detects loaded packages outside comments", () => {
  expect(loadsPackage(["\\usepackage[x]{amsmath, cleveref}"], "cleveref")).toBe(true);
  expect(loadsPackage(["% \\usepackage{hyperref}"], "hyperref")).toBe(false);
});

it("finds the caption of the figure that shows an image", () => {
  const texts = { "main.tex": "\\begin{figure}\n\\includegraphics[width=2cm]{figures/leaf}\n\\caption[Short]{A \\textbf{leaf} in autumn.}\n\\end{figure}" };
  expect(captionFor("figures/leaf.png", texts)).toBe("A leaf in autumn.");
  expect(captionFor("figures/other.png", texts)).toBe("");
});
