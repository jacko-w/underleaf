import { describe, expect, it } from "vitest";
import { toMarkdown, type ExportInput, type Passage } from "./markdown";
import type { CommentThread } from "./overleaf";

const figure = (file: string, caption: string, label: string, options = "width=\\linewidth") =>
  `\\begin{figure}[htbp]\n  \\centering\n  \\includegraphics[${options}]{${file}}\n  \\caption{${caption}}\n  \\label{${label}}\n\\end{figure}`;

/** A passage holding `text`, which must occur in the file. */
function passage(texts: Record<string, string>, section: string, path: string, text: string): Passage {
  const from = texts[path].indexOf(text);
  expect(from).toBeGreaterThanOrEqual(0);
  return { section, path, from, to: from + text.length, line: texts[path].slice(0, from).split("\n").length, text };
}

function convert(body: string, extra: Partial<ExportInput> = {}) {
  const texts = { "main.tex": `\\begin{document}\n${body}\n\\end{document}\n`, ...extra.texts };
  return toMarkdown({
    main: "main.tex", files: [], aux: [], comments: [],
    // Passages arrive with comments already blanked.
    passages: [passage(texts, "s", "main.tex", body)].map(p => ({
      ...p, text: p.text.replace(/(?<!\\)%[^\n]*/g, m => " ".repeat(m.length)),
    })),
    ...extra, texts,
  });
}

const comment = (body: string, selected: string, id = "t", messages = ["Why?"]): CommentThread => {
  const at = body.indexOf(selected);
  const before = body.slice(0, at).split("\n");
  const line = before.length + 1;
  return {
    threadId: id, docId: "d", path: "main.tex", position: 0, line, column: before.at(-1)!.length + 1,
    selectedText: selected, resolved: false,
    context: { startLine: line, endLine: line, before: [], after: [], line: body.split("\n")[line - 2] },
    messages: messages.map((content, i) => ({ id: String(i), content, user: { name: i ? "Bo" : "Ann", first_name: null, last_name: null } })),
  };
};

describe("figures", () => {
  const main = [
    "\\graphicspath{{figures/}}", "\\begin{document}",
    "\\section{Secret one}", figure("a", "Hidden first.", "fig:a"),
    "\\section{Chosen}", "Growth is shown in Figure~\\ref{fig:two}.",
    figure("two", "Leaf growth.", "fig:two"),
    "It matches Figure~\\ref{fig:five} and again Figure~\\ref{fig:five}.",
    "\\section{Secret two}", "Private words about three.",
    figure("c", "Third.", "fig:c"), figure("d", "Fourth.", "fig:d"),
    "Private words about five.",
    figure("plots.pdf", "Yield by plot.", "fig:five", "page=2,width=3cm"),
    "\\end{document}",
  ].join("\n");
  const texts = { "main.tex": main };
  const chosen = main.slice(main.indexOf("\\section{Chosen}"), main.indexOf("\\section{Secret two}"));
  const aux = [["a", 1], ["two", 2], ["c", 3], ["d", 4], ["five", 5]]
    .map(([key, n]) => `\\newlabel{fig:${key}}{{${n}}{1}{}{figure.${n}}{}}`).join("\n");

  it("exports only the figures the selection shows or refers to", () => {
    const result = toMarkdown({
      main: "main.tex", texts, aux: [aux], comments: [],
      files: ["figures/a.png", "figures/two.png", "figures/c.png", "figures/d.png", "figures/plots.pdf"],
      passages: [passage(texts, "chosen", "main.tex", chosen)],
    });
    expect(result.figures).toEqual([
      { path: "figures/two.png", page: 1, name: "Figure_2.png", number: "2", referenced: false },
      { path: "figures/plots.pdf", page: 2, name: "Figure_5.png", number: "5", referenced: true },
    ]);
    expect(result.markdown).toBe([
      "# Chosen",
      "Growth is shown in Figure 2.",
      "![Figure 2](Figure_2.png)",
      "**Figure 2.** Leaf growth.",
      "It matches Figure 5 and again Figure 5.",
      "![Figure 5](Figure_5.png)",
      "**Figure 5.** Yield by plot.",
    ].join("\n\n") + "\n");
    expect(result.problems).toEqual([]);
    expect(result.markdown).not.toMatch(/Private|Hidden|Third|Fourth/);
  });

  it("counts figures only while the count agrees with the labelled ones", () => {
    const body = `${figure("a.png", "One.", "fig:a")}\n\\begin{figure}\n\\includegraphics{b.jpg}\n\\includegraphics{a.png}\n\\caption{Two.}\n\\end{figure}`;
    const files = ["a.png", "b.jpg"];
    const trusted = convert(body, { files, aux: ["\\newlabel{fig:a}{{1}{1}}"] });
    expect(trusted.figures.map(f => f.name)).toEqual(["Figure_1.png", "Figure_2a.jpg"]);
    expect(trusted.markdown).toContain("![Figure 2b](Figure_1.png)");
    const untrusted = convert(body, { files, aux: ["\\newlabel{fig:a}{{2.1}{1}}"] });
    expect(untrusted.figures.map(f => f.name)).toEqual(["Figure_2.1.png", "Figure_unnumbered_1.jpg"]);
    expect(untrusted.problems).toContain("Some figures have no certain number. Label them and recompile.");
  });

  it("reports images it cannot export", () => {
    const result = convert("\\includegraphics[trim=1 2 3 4]{a.png} \\includegraphics{b.svg} \\includegraphics{c}", { files: ["a.png"] });
    expect(result.problems).toEqual([
      "a.png: trim and clip are not applied.",
      "b.svg: SVG and EPS images cannot be exported.",
      "c: image not found.",
    ]);
  });
});

describe("text", () => {
  it("converts structure and inline markup, keeping what it does not know", () => {
    const result = convert([
      "\\subsection{A \\emph{study}}\\label{sec:a}",
      "% a note to drop",
      "Some \\textbf{bold}, \\textit{italic} and \\texttt{a\\_b} in ``quotes''~here -- 50\\% \\& more.",
      "\\subsubsection*{Lists}",
      "\\begin{itemize}", "  \\item One", "  \\begin{enumerate}", "    \\item Inner", "    \\item Next", "  \\end{enumerate}", "  \\item Two", "\\end{itemize}",
      "\\begin{quote}", "Said.", "\\end{quote}",
      "See\\footnote{A \\href{https://example.org/a_b}{link}.} and \\url{https://example.org}.",
      "Keep \\unknown[x]{some text} and \\begin{theorem}Truth.\\end{theorem}",
    ].join("\n"));
    expect(result.markdown).toBe([
      "# A *study*",
      "Some **bold**, *italic* and `a_b` in “quotes” here – 50% & more.",
      "## Lists",
      "- One\n  1. Inner\n  2. Next\n- Two",
      "> Said.",
      "See[^1] and <https://example.org>.\nKeep \\unknown[x]{some text} and",
      "\\begin{theorem}\nTruth.\n\\end{theorem}",
      "[^1]: A [link](https://example.org/a_b).",
    ].join("\n\n") + "\n");
  });

  it("writes equations, citations, references and tables", () => {
    const result = convert([
      "Inline $a_1 *b*$ and \\(c\\), see \\eqref{eq:one} and \\ref{sec:gone}.",
      "\\begin{equation}\\label{eq:one}", "  E = mc^2", "\\end{equation}",
      "\\begin{align}", "  a &= b \\label{eq:two} \\\\", "  c &= d \\nonumber", "\\end{align}",
      "\\[ x \\]",
      "Known \\cite{a,b}, \\citep[see][p.~3]{c}.",
      "\\begin{table}[h]", "\\centering", "\\begin{tabular}{cc}", "a & b \\\\", "\\end{tabular}", "\\caption{Counts.}\\label{tab:c}", "\\end{table}",
    ].join("\n"), { aux: ["\\newlabel{eq:one}{{1}{1}}\n\\newlabel{eq:two}{{2}{1}}\n\\newlabel{tab:c}{{4}{1}}"] });
    expect(result.markdown).toBe([
      "Inline $a_1 *b*$ and $c$, see (1) and [ref: sec:gone].",
      "$$\nE = mc^2 \\tag{1}\n$$",
      "$$\n\\begin{align*}\na &= b \\tag{2} \\\\\nc &= d\n\\end{align*}\n$$",
      "$$\nx\n$$",
      "Known [@a; @b], [see @c, p. 3].",
      "```latex\n\\begin{tabular}{cc}\na & b \\\\\n\\end{tabular}\n```",
      "**Table 4.** Counts.",
    ].join("\n\n") + "\n");
    expect(result.problems).toEqual(["Unresolved reference: sec:gone"]);
  });
});

describe("comments", () => {
  const body = [
    "\\section{Chosen}",
    "The yield rose sharply in June.",
    "",
    "We fit $y = ax + b$ to it, see \\href{https://example.org}{the data}.",
    "",
    "Last words.",
  ].join("\n");

  it("highlights the passage and quotes the thread after its paragraph", () => {
    const result = convert(body, { comments: [comment(body, "rose sharply", "t", ["How much?", "Twofold."])] });
    expect(result.markdown).toContain([
      "The yield ==rose sharply== in June.",
      "> **Reviewer comment** (Ann): How much?\n>\n> **Bo**: Twofold.",
      "We fit",
    ].join("\n\n"));
  });

  it("marks maths and links whole", () => {
    const result = convert(body, { comments: [comment(body, "= ax", "m"), comment(body, "the da", "l")] });
    expect(result.markdown).toContain("We fit ==$y = ax + b$== to it, see ==[the data](https://example.org)==.");
    expect(result.markdown.match(/Reviewer comment/g)).toHaveLength(2);
  });

  it("leaves no markers behind inside protected or rebuilt elements", () => {
    const text = [
      "Run \\texttt{make all} and \\mbox{keep this}.",
      "",
      "\\begin{figure}", "\\resizebox{2cm}{!}{\\includegraphics{a.png}}", "\\caption{A green leaf.}", "\\end{figure}",
    ].join("\n");
    const result = convert(text, {
      files: ["a.png"],
      comments: [comment(text, "all", "a"), comment(text, "this", "b"), comment(text, "green", "c")],
    });
    expect(result.markdown).toContain("Run ==`make all`== and ==\\mbox{keep this}==.");
    expect(result.markdown).toContain("![Figure 1](Figure_1.png)\n\n**Figure 1.** A ==green== leaf.\n\n> **Reviewer comment** (Ann): Why?");
    expect(result.markdown).not.toMatch(/[\uE000-\uF8FF]/);
    expect(result.markdown.match(/Reviewer comment/g)).toHaveLength(3);
  });

  it("lists comments it cannot place and only counts those elsewhere", () => {
    const lost = { ...comment(body, "Last words", "lost"), selectedText: "First words" };
    const elsewhere = { ...comment(body, "June", "far"), path: "other.tex" };
    const result = convert(body, { comments: [lost, elsewhere, { ...comment(body, "June"), resolved: true }] });
    expect(result.markdown).not.toContain("==");
    expect(result.problems).toEqual([
      "A comment by Ann at main.tex, line 7, could not be placed.",
      "1 comment outside the selected text left out.",
    ]);
  });
});
