import { expect, it } from "vitest";
import { extractBibKeys } from "./latex";
import { figureProblem, figureSource, inMath, matchesCitation, mathSource, onOwnLines, shortAuthors, symbols } from "./writing";

it("recognises unfinished maths and ignores comments, escaped dollars and verbatim commands", () => {
  for (const start of ["$", "$$", "\\(", "\\[", "\\begin{align*}", "\\begin{equation}"]) {
    expect(inMath("Text " + start + " x + ")).toBe(true);
  }
  expect(inMath("\\$5 % $\n\\verb|$| $a$ \\[b\\] \\(c\\) \\begin{align}x\\end{align}")).toBe(false);
});

it("reads two inline formulas written back to back", () => {
  expect(inMath("$\\alpha$$\\beta$ ")).toBe(false);
  expect(inMath("$\\alpha$$")).toBe(true);
  expect(inMath("$$x$$ ")).toBe(false);
});

it("separates control words from following letters without nesting delimiters", () => {
  expect(mathSource("\\alpha", "bare", "x")).toBe("\\alpha ");
  expect(mathSource("\\alpha", "bare", "_")).toBe("\\alpha");
  expect(mathSource("\\alpha", "inline", "x")).toBe("$\\alpha$");
  expect(mathSource("x+y", "display", "")).toBe("\\[\nx+y\n\\]");
  expect(mathSource("x", "numbered", "")).toBe("\\begin{equation}\nx\n\\end{equation}");
});

it("finds symbols by meaning and keeps distinct case-sensitive commands", () => {
  expect(symbols.find(item => item.search.includes("approximately"))?.command).toBe("\\approx");
  expect(symbols.filter(item => item.search.includes("delta")).map(item => item.command)).toEqual(["\\delta", "\\Delta"]);
});

it("searches author, date, nested title and key together", () => {
  const [entry] = extractBibKeys('@article{test, booktitle={Other}, title={The {ABC} study}, author="Lee, A.", date={2024-01}}');
  expect(matchesCitation(entry, "abc lee 2024 test")).toBe(true);
  expect(matchesCitation(entry, "other")).toBe(false);
});

it("shortens authors the way a citation reads", () => {
  expect(shortAuthors("Lee, Ana")).toBe("Lee");
  expect(shortAuthors("Donald E. Knuth")).toBe("Knuth");
  expect(shortAuthors("von Neumann, John and Ng, Bo")).toBe("von Neumann and Ng");
  expect(shortAuthors("Lee, A. and Ng, B. and Moss, C.")).toBe("Lee et al.");
  expect(shortAuthors("Lee, A. and others")).toBe("Lee et al.");
  expect(shortAuthors("")).toBe("");
});

const figure = { path: "figures/leaf.png", width: 80, placement: "htbp", caption: "A leaf.", label: "fig:leaf" };

it("writes a figure and omits empty fields", () => {
  expect(figureSource(figure)).toBe("\\begin{figure}[htbp]\n\t\\centering\n\t\\includegraphics[width=0.8\\linewidth]{figures/leaf.png}\n\t\\caption{A leaf.}\n\t\\label{fig:leaf}\n\\end{figure}");
  const bare = figureSource({ ...figure, width: 100, caption: " " });
  expect(bare).toContain("[width=\\linewidth]");
  expect(bare).not.toMatch(/caption|label\{/);
});

it("adds newlines only where a block needs them", () => {
  expect(onOwnLines("x", "", "\n")).toBe("x");
  expect(onOwnLines("x", "\n", "")).toBe("x\n");
  expect(onOwnLines("x", "a", "b")).toBe("\nx\n");
});

it("explains why a figure can't be inserted", () => {
  const none = new Set<string>();
  expect(figureProblem(figure, none, false)).toBe("");
  expect(figureProblem(figure, none, true)).not.toBe("");
  expect(figureProblem(figure, new Set(["fig:leaf"]), false)).not.toBe("");
  for (const change of [{ path: "a#.png" }, { caption: "a}{b" }, { caption: "50% done" }, { label: "a b" }]) {
    expect(figureProblem({ ...figure, ...change }, none, false)).not.toBe("");
  }
  expect(figureProblem({ ...figure, caption: "50\\% of \\textbf{it}" }, none, false)).toBe("");
});
