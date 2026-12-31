// Searching the text of one PDF page, mapped back to pdf.js text items.
import { escapeRegExp } from "./projectSearch";

export interface TextPosition {
  item: number;
  offset: number;
}

export interface PageIndex {
  text: string;
  /** Source of each UTF-16 unit of `text`. */
  map: TextPosition[];
}

export interface PageMatch {
  start: TextPosition;
  /** `offset` is exclusive. */
  end: TextPosition;
}

export function indexPage(items: { str: string; hasEOL: boolean }[]): PageIndex {
  let text = "";
  const map: TextPosition[] = [];
  const add = (char: string, item: number, offset: number) => {
    if (/\s/.test(char)) {
      if (!text || text.endsWith(" ")) return;
      char = " ";
    }
    text += char;
    map.push({ item, offset });
  };
  items.forEach(({ str, hasEOL }, item) => {
    for (let offset = 0; offset < str.length; offset++) add(str[offset], item, offset);
    if (!hasEOL) return;
    if (/\p{L}[-\u00ad\u2010]$/u.test(text)) {
      // A lower-case continuation means the hyphen only broke the word.
      let next = item + 1;
      while (next < items.length && !items[next].str.trim()) next++;
      if (/^\s*\p{Ll}/u.test(items[next]?.str ?? "")) {
        text = text.slice(0, -1);
        map.pop();
      }
    } else add(" ", item, str.length);
  });
  return { text, map };
}

export function findInPage({ text, map }: PageIndex, query: string): PageMatch[] {
  const needle = query.replace(/\s+/g, " ");
  if (!needle.trim()) return [];
  return [...text.matchAll(new RegExp(escapeRegExp(needle), "giu"))].map((found) => {
    const last = map[found.index + found[0].length - 1];
    return { start: map[found.index], end: { item: last.item, offset: last.offset + 1 } };
  });
}
