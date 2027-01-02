// The little Markdown that answers use, as blocks for plain elements: paragraphs, lists, headings and
// fenced code. Citations stay where they were cut out of the text. Nothing here builds HTML.
import type { Cite, Segment } from "./chat";

export type Part = { text: string; cite?: { cite: Cite; at: number } };
export interface Item { parts: Part[]; nested: boolean }
export type Block =
  | { kind: "paragraph" | "heading"; parts: Part[] }
  | { kind: "list"; ordered: boolean; start: number; items: Item[] }
  | { kind: "code"; text: string };

/** The segments as lines. A citation gets a space between it and the word before. */
function lines(segments: Segment[]) {
  const out: Part[][] = [[]];
  segments.forEach((segment, at) => {
    const line = () => out[out.length - 1]!;
    if (segment.cite) {
      const before = line().at(-1);
      if (before && (before.cite || !/[\s([]$/.test(before.text))) line().push({ text: " " });
      line().push({ text: segment.text, cite: { cite: segment.cite, at } });
      return;
    }
    segment.text.split("\n").forEach((piece, i) => {
      if (i) out.push([]);
      if (piece) line().push({ text: piece });
    });
  });
  return out;
}

export function blocks(segments: Segment[]): Block[] {
  const out: Block[] = [];
  // Whether a blank line ended what came before, and the code between two fences.
  let gap = false;
  let code: string[] | null = null;
  for (const line of lines(segments)) {
    const text = line.map(part => part.text).join("");
    const fence = /^\s*```/.test(text);
    if (code) {
      if (fence) {
        out.push({ kind: "code", text: code.join("\n") });
        code = null;
      } else code.push(text);
      continue;
    }
    if (fence) {
      code = [];
      continue;
    }
    if (!text.trim()) {
      gap = true;
      continue;
    }
    // Takes a marker off the front, which is always plain text.
    const without = (marker: string) => line[0]!.cite ? line
      : [{ text: line[0]!.text.slice(marker.length) }, ...line.slice(1)].filter(part => part.text);
    const last = out.at(-1);
    const heading = /^#{1,6}\s+/.exec(text);
    const item = /^(\s*)(?:[-*+]|(\d{1,3})[.)])\s+/.exec(text);
    if (heading) {
      out.push({ kind: "heading", parts: without(heading[0]) });
    } else if (item) {
      const ordered = item[2] !== undefined;
      const next = { parts: without(item[0]), nested: item[1]!.length > 1 };
      // A blank line between two items does not start another list.
      if (last?.kind === "list" && last.ordered === ordered) last.items.push(next);
      else out.push({ kind: "list", ordered, start: Number(item[2] ?? 1), items: [next] });
    } else if (last?.kind === "list" && !gap && /^\s/.test(text)) {
      last.items.at(-1)!.parts.push({ text: " " }, ...without(/^\s*/.exec(text)![0]));
    } else if (last?.kind === "paragraph" && !gap) {
      last.parts.push({ text: "\n" }, ...line);
    } else {
      out.push({ kind: "paragraph", parts: line });
    }
    gap = false;
  }
  // A fence still open while the answer streams.
  if (code) out.push({ kind: "code", text: code.join("\n") });
  return out;
}
