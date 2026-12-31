import { expect, it } from "vitest";
import { extractBibKeys } from "./latex";
import { inMath, matchesCitation, mathSource, symbols } from "./writing";

it("recognises unfinished maths and ignores comments, escaped dollars and verbatim commands", () => {
  for (const start of ["$", "$$", "\\(", "\\[", "\\begin{align*}", "\\begin{equation}"]) {
    expect(inMath("Text " + start + " x + ")).toBe(true);
  }
  expect(inMath("\\$5 % $\n\\verb|$| $a$ \\[b\\] \\(c\\) \\begin{align}x\\end{align}")).toBe(false);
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
