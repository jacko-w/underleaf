// Literal search and replace across project sources.

export interface Match {
  from: number;
  to: number;
  line: number;
  column: number;
  preview: string;
  /** Where the match starts within `preview`. */
  previewFrom: number;
}

export interface SearchOptions {
  matchCase: boolean;
  wholeWord: boolean;
}

export function escapeRegExp(text: string) {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/** Text sources that project search covers. Folders that Version history skips are left out. */
export function searchable(path: string) {
  return /\.(tex|ltx|bib|sty|cls|bst|tikz|md|txt)$/i.test(path) &&
    !path.split("/").some((part) => part.startsWith(".") || /^(build|target|node_modules)$/i.test(part));
}

export function findMatches(text: string, query: string, { matchCase, wholeWord }: SearchOptions): Match[] {
  if (!query) return [];
  let source = escapeRegExp(query);
  if (wholeWord) source = `(?<![\\p{L}\\p{N}_])${source}(?![\\p{L}\\p{N}_])`;
  const matches: Match[] = [];
  let line = 1;
  let lineStart = 0;
  for (const found of text.matchAll(new RegExp(source, matchCase ? "gu" : "giu"))) {
    const from = found.index;
    const to = from + found[0].length;
    for (let next = text.indexOf("\n", lineStart); next >= 0 && next < from; next = text.indexOf("\n", lineStart)) {
      line++;
      lineStart = next + 1;
    }
    const end = text.indexOf("\n", from);
    const start = Math.max(lineStart, from - 40);
    matches.push({
      from,
      to,
      line,
      column: from - lineStart + 1,
      preview: text.slice(start, Math.min(end < 0 ? text.length : end, to + 60)).replace(/\r$/, ""),
      previewFrom: from - start,
    });
  }
  return matches;
}

/** `matches` must be in document order; `replacement` is inserted as typed. */
export function replaceMatches(text: string, matches: Pick<Match, "from" | "to">[], replacement: string) {
  let result = "";
  let end = 0;
  for (const match of matches) {
    result += text.slice(end, match.from) + replacement;
    end = match.to;
  }
  return result + text.slice(end);
}
