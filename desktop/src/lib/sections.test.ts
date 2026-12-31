import { describe, expect, it } from "vitest";
import type { SectionRow } from "./exporting";
import { checkState, toggle } from "./sections";

const row = (id: string, level: number, extra: Partial<SectionRow> = {}): SectionRow =>
  ({ id, level, title: id, path: "main.tex", line: 1, state: "hidden", front: false, blocked: false, ...extra });

describe("section tree", () => {
  const rows = [row("front", 0, { front: true }), row("a", 2), row("a1", 3), row("a2", 3, { blocked: true }), row("b", 2)];

  it("ticks a heading with what is below it, and shows the mixed state", () => {
    expect([...toggle(rows, 0, new Set())]).toEqual(["front"]);
    const all = toggle(rows, 1, new Set());
    expect([...all]).toEqual(["a", "a1"]);
    expect(checkState(rows, 1, new Set(["a1"]))).toEqual({ checked: false, mixed: true });
    expect([...toggle(rows, 1, all)]).toEqual([]);
  });
});
