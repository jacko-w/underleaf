import { expect, it } from "vitest";
import { foldRanges } from "./folding";

function folded(text: string) {
  return [...foldRanges(text)]
    .sort(([a], [b]) => a - b)
    .map(([start, range]) => [text.slice(start, range.from), text.slice(range.from, range.to)]);
}

it("folds nested sections up to the next heading of the same level", () => {
  const text = "\\begin{document}\n\\section{A}\na\n\\subsection{B}\nb\n\n\\section{C}\nc\n\n\\end{document}";
  expect(folded(text)).toEqual([
    ["\\section{A}", "\na\n\\subsection{B}\nb"],
    ["\\subsection{B}", "\nb"],
    ["\\section{C}", "\nc"],
  ]);
});

it("folds environments but not unclosed, commented or verbatim ones", () => {
  expect(folded("\\begin{itemize}\n  \\item x\n\\end{itemize}")).toEqual([["\\begin{itemize}", "\n  \\item x\n"]]);
  expect(folded("\\begin{figure}\n\\begin{center}\n\\end{figure}")).toEqual([]);
  expect(folded("% \\begin{itemize}\nx\n\\end{itemize}\n\\begin{a}\\end{a}")).toEqual([]);
  expect(folded("\\begin{verbatim}\n\\section{x}\n\\begin{a}\n\\end{verbatim}")).toEqual([
    ["\\begin{verbatim}", "\n\\section{x}\n\\begin{a}\n"],
  ]);
});

it("ends a section where its surrounding environment ends", () => {
  expect(folded("\\begin{appendices}\n\\section{A}\na\n\\end{appendices}\nafter")[1]).toEqual(["\\section{A}", "\na"]);
});
