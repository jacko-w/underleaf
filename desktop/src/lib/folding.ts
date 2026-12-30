// Fold ranges for LaTeX sections and environments.

export interface FoldRange {
  from: number;
  to: number;
}

const LEVELS = ["part", "chapter", "section", "subsection", "subsubsection", "paragraph", "subparagraph"];
const VERBATIM = /^(verbatim\*?|Verbatim|lstlisting|minted|comment)$/;
const TOKEN = /\\(begin|end)\s*\{([^{}]*)\}/g;
const HEADING = new RegExp(`^\\s*\\\\(${LEVELS.join("|")})(?![a-zA-Z])`);

/** Blanks escapes, inline verbatim and comments without moving anything else. */
function code(line: string) {
  const plain = line
    .replace(/\\\\|\\%/g, "  ")
    .replace(/\\verb\*?([^a-zA-Z*\s]).*?\1/g, (s) => " ".repeat(s.length));
  const comment = plain.indexOf("%");
  return comment < 0 ? plain : plain.slice(0, comment);
}

/** Ranges keyed by the start of the line that carries the fold marker. */
export function foldRanges(text: string): Map<number, FoldRange> {
  const ranges = new Map<number, FoldRange>();
  const sections = new Map<number, FoldRange>();
  const environments: { name: string; lineStart: number; lineEnd: number }[] = [];
  const headings: { level: number; depth: number; lineStart: number; lineEnd: number }[] = [];
  let verbatim = "";
  let lineStart = 0;
  let lastText = 0; // end of the latest non-blank line

  const closeSections = (keep: (heading: { level: number; depth: number }) => boolean) => {
    while (headings.length && !keep(headings[headings.length - 1])) {
      const heading = headings.pop()!;
      if (lastText > heading.lineEnd) sections.set(heading.lineStart, { from: heading.lineEnd, to: lastText });
    }
  };

  for (const line of text.split("\n")) {
    const lineEnd = lineStart + line.length;
    let rest = line;
    let offset = 0;
    if (verbatim) {
      const end = line.indexOf(`\\end{${verbatim}}`);
      if (end < 0) rest = "";
      else {
        offset = end;
        rest = line.slice(end);
      }
    }
    const source = rest.includes("\\") || rest.includes("%") ? code(rest) : rest;

    const heading = !verbatim && HEADING.exec(source);
    if (heading) {
      const level = LEVELS.indexOf(heading[1]);
      closeSections((open) => open.level < level);
      headings.push({ level, depth: environments.length, lineStart, lineEnd });
    }

    for (const token of source.matchAll(TOKEN)) {
      const [, kind, name] = token;
      if (verbatim) {
        if (kind !== "end" || name !== verbatim) continue;
        verbatim = "";
      }
      if (kind === "begin") {
        environments.push({ name, lineStart, lineEnd });
        if (VERBATIM.test(name)) {
          verbatim = name;
          // The rest of this line is literal, apart from a closing tag.
          if (!source.includes(`\\end{${name}}`, token.index)) break;
        }
        continue;
      }
      if (name === "document") closeSections(() => false);
      const index = environments.map((e) => e.name).lastIndexOf(name);
      if (index < 0) continue;
      const matched = index === environments.length - 1;
      closeSections((open) => open.depth <= index);
      const [open] = environments.splice(index);
      // An environment left open inside means neither can be folded reliably.
      if (matched && name !== "document" && open.lineStart !== lineStart) {
        ranges.set(open.lineStart, { from: open.lineEnd, to: lineStart + offset + token.index });
      }
    }

    if (line.trim()) lastText = lineEnd;
    lineStart = lineEnd + 1;
  }
  closeSections(() => false);
  for (const [start, range] of sections) ranges.set(start, range);
  return ranges;
}
