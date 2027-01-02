import { expect, it } from "vitest";
import { blocks, type Block } from "./answer";

const plain = (text: string) => blocks([{ text, cite: null }]);
const text = (block: Block): unknown => block.kind === "code" ? block.text
  : block.kind === "list" ? block.items.map(item => item.parts.map(p => p.text).join(""))
    : block.parts.map(p => p.text).join("");

it("reads paragraphs, lists, numbered lists, headings and code", () => {
  const found = plain(
    "## Before reporting\nCheck two things:\n- the labels use\n  clock time\n- every station\n\n- all six records\n\n"
    + "2. Then plot.\n3) Then write.\n\n```\n- not a list\n```\nDone.\nReally.");
  expect(found.map(b => [b.kind, text(b)])).toEqual([
    ["heading", "Before reporting"],
    ["paragraph", "Check two things:"],
    ["list", ["the labels use clock time", "every station", "all six records"]],
    ["list", ["Then plot.", "Then write."]],
    ["code", "- not a list"],
    ["paragraph", "Done.\nReally."],
  ]);
  expect(found[3]).toMatchObject({ ordered: true, start: 2 });
});

it("keeps citations in their place, apart from the word before", () => {
  const cite = { verified: true, target: null };
  const found = blocks([
    { text: "- all six records", cite: null },
    { text: "[a.py:1-2]", cite },
    { text: "[b.py:3-4]", cite },
    { text: ".\n- (", cite: null },
    { text: "[c.py:5-6]", cite },
    { text: ")", cite: null },
  ]);
  expect(found).toHaveLength(1);
  expect(text(found[0]!)).toEqual(["all six records [a.py:1-2] [b.py:3-4].", "([c.py:5-6])"]);
  const first = found[0]!.kind === "list" ? found[0]!.items[0]!.parts : [];
  expect(first.filter(p => p.cite).map(p => p.cite!.at)).toEqual([1, 2]);
});
