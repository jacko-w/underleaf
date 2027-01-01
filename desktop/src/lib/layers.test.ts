import { describe, expect, it } from "vitest";
import {
  between, defaults, duration, edge, loadShortcuts, measure, moveTool, outline, paperWidth, panelBox, pitch, rail, settled,
  sideOf, sides, toolIds, tools, type Open, type Scene, type Tool,
} from "./layers";

const reading = (id: Tool) => !!tools[id].reading;
const scene = (width: number, left: Tool | null, right: Tool | null, fit?: "beside" | "large") =>
  measure(width, { left, right }, reading, fit);

describe("geometry", () => {
  it("keeps the writing measure whatever is open", () => {
    const pairs: Open[] = [
      { left: null, right: null }, { left: "files", right: null }, { left: null, right: "ask" },
      { left: null, right: "pdf" }, { left: "review", right: "pdf" },
    ];
    for (const width of [900, 1100, 1327, 1328, 1440, 1512, 1920]) {
      for (const open of pairs) {
        if (open.left && open.right && width < 1440) continue;
        const now = measure(width, open, reading, "beside");
        expect(now.span).toBe(paperWidth(width));
        expect(now.start).toBeGreaterThanOrEqual(74);
        expect(now.start + now.span).toBeLessThanOrEqual(width - 74);
        const frame = settled(now);
        for (const side of sides) {
          if (!open[side]) continue;
          const box = panelBox(frame, side);
          expect(box.x).toBeGreaterThanOrEqual(edge);
          expect(box.x + box.width).toBeLessThanOrEqual(width - edge);
        }
      }
    }
  });

  it("matches the specified sizes in both width classes", () => {
    expect(scene(1512, "files", "ask")).toMatchObject({ lw: 332, rw: 332, span: 700 });
    expect(scene(1512, null, "pdf")).toMatchObject({ rw: 660, start: 78, cover: null });
    expect(scene(1440, "files", "ask")).toMatchObject({ lw: 296, rw: 296, span: 700 });
    expect(scene(1440, null, "pdf")).toMatchObject({ rw: 592, start: 74 });
    expect(scene(1100, "files", null)).toMatchObject({ lw: 296, span: 656 });
    expect(scene(900, "files", null)).toMatchObject({ lw: 296, span: 456 });
  });

  it("shares a wide desk and gives the room back", () => {
    expect(scene(1512, "files", "pdf")).toMatchObject({ lw: 332, rw: 332, cover: null });
    const both = measure(1700, { left: "sync", right: "pdf" }, () => true);
    expect(both.lw).toBe(both.rw);
    expect(scene(1700, "files", "pdf").rw).toBeLessThan(scene(1700, null, "pdf").rw);
  });

  it("puts a reading panel in the paper's place when the window is narrow", () => {
    for (const width of [900, 1100, 1327]) {
      const proof = scene(width, null, "pdf");
      expect(proof).toMatchObject({ cover: "right", span: 660, rw: 660 });
      expect(panelBox(settled(proof), "right").x).toBe(proof.start);
      expect(settled(proof).paper).toBe(0);
      // Both rails stay on screen.
      expect(proof.start).toBeGreaterThanOrEqual(74);
      expect(scene(width, null, "pdf", "beside")).toMatchObject({ cover: null, span: paperWidth(width) });
    }
    expect(scene(1328, null, "pdf").cover).toBeNull();
    expect(scene(1512, null, "pdf", "large")).toMatchObject({ cover: "right", rw: 820 });
    // Another open tool returns to the split view.
    expect(scene(1512, "files", "pdf", "large").cover).toBeNull();
    expect(measure(1100, { left: "sync", right: null }, () => true).cover).toBe("left");
  });
});

describe("motion", () => {
  const steps = (from: Scene, to: Scene) =>
    Array.from({ length: 41 }, (_, i) => between(from, to, duration(from, to) * i / 40));

  it("opens and closes on one clock without changing the panel's width", () => {
    const bare = scene(1512, null, null);
    const open = scene(1512, null, "pdf");
    expect(duration(bare, open)).toBe(280);
    const frames = steps(bare, open);
    expect(frames[0]).toMatchObject({ start: bare.start, right: { tool: "pdf", grown: 0, leaving: false } });
    expect(frames[40]).toEqual(settled(open));
    expect(new Set(frames.map(f => f.rw)).size).toBe(1);
    expect(new Set(frames.map(f => f.span)).size).toBe(1);
    frames.slice(1).forEach((f, i) => {
      expect(f.start).toBeLessThanOrEqual(frames[i].start);
      expect(f.right!.grown).toBeGreaterThanOrEqual(frames[i].right!.grown);
    });
    const closing = steps(open, bare);
    expect(closing[0].right).toMatchObject({ grown: 1, leaving: true });
    expect(closing[20].rw).toBe(open.rw);
    expect(closing[40].right).toBeNull();
  });

  it("retracts a replaced tool before the next one grows, and draws one shell a side", () => {
    const files = scene(1512, "files", "ask");
    const review = scene(1512, "review", "ask");
    expect(duration(files, review)).toBe(360);
    const at = (ms: number) => between(files, review, ms);
    expect(at(0).left).toMatchObject({ tool: "files", leaving: true });
    expect(at(179).left).toMatchObject({ tool: "files" });
    expect(at(179).left!.grown).toBeLessThan(.01);
    expect(at(181).left).toMatchObject({ tool: "review", leaving: false });
    expect(at(181).right).toMatchObject({ tool: "ask", grown: 1 });
  });

  it("widens the panel that stays when its neighbour closes", () => {
    const frames = steps(scene(1700, "files", "pdf"), scene(1700, null, "pdf"));
    frames.slice(1).forEach((f, i) => expect(f.rw).toBeGreaterThanOrEqual(frames[i].rw));
    expect(frames[20].right).toMatchObject({ grown: 1, leaving: false });
  });

  it("swaps the paper for a covering panel", () => {
    const frames = steps(scene(900, null, null), scene(900, null, "pdf"));
    expect(frames[0].paper).toBe(1);
    expect(frames[30].paper).toBe(0);
    expect(frames[40].paper).toBe(0);
    expect(steps(scene(900, null, "pdf"), scene(900, null, null))[40].paper).toBe(1);
  });

  it("grows one closed outline out of the circle", () => {
    for (const grown of [0, .1, .4, .8, 1]) {
      const { path, revealed } = outline(332, 958, 214, grown);
      expect(path.match(/M/g)).toHaveLength(1);
      expect(path.endsWith("a 21 21 0 0 1 0 -42 Z")).toBe(true);
      expect(path).not.toMatch(/NaN|Infinity/);
      expect(revealed).toBeGreaterThanOrEqual(0);
    }
    expect(outline(332, 958, 214, 0).revealed).toBe(0);
    expect(outline(332, 958, 214, 1)).toMatchObject({ revealed: 1, path: expect.stringContaining("H 308 a 24 24") });
  });
});

describe("shortcuts", () => {
  it("keeps groups on screen", () => {
    for (const height of [560, 900, 982]) {
      for (const share of [0, .23, .95]) {
        for (const side of sides) {
          const column = rail(side, 5, { start: 222, span: 456 }, height, share);
          expect(column.y).toBeGreaterThanOrEqual(74);
          expect(column.y + 4 * pitch).toBeLessThanOrEqual(height - 74);
        }
      }
    }
  });

  it("offers every destination", () => {
    for (const id of ["files", "search", "review", "sync", "history", "settings", "overleaf", "pdf", "figure", "ask",
      "verify", "export", "table"] as Tool[]) {
      expect(toolIds).toContain(id);
      expect(tools[id].popover).toBeUndefined();
    }
    for (const id of ["grammar", "incognito", "words"] as Tool[]) expect(tools[id].popover).toBeGreaterThan(200);
  });

  it("keeps saved sides, order and heights, and carries Research over to Ask", () => {
    const old = { left: ["review", "pdf"], right: ["files", "research", "table"], heights: { left: 0.3 } };
    const saved = loadShortcuts(JSON.stringify(old));
    expect(saved).toEqual({ left: ["review", "pdf"], right: ["files", "ask", "table"], heights: { left: 0.3 } });
    expect(sideOf(saved, "pdf")).toBe("left");
    expect(sideOf(saved, "ask")).toBe("right");
    expect(sideOf(saved, "history")).toBe("left");
    const moved = moveTool(saved, "ask", "left", 0);
    expect(moved.left).toEqual(["ask", "review", "pdf"]);
    expect(moveTool(moved, "ask", "hidden").left).toEqual(["review", "pdf"]);
  });

  it("starts again from the defaults if the preference is damaged", () => {
    for (const raw of [null, "broken", "{}", JSON.stringify({ left: ["files", "files"], right: [], heights: {} }),
      JSON.stringify({ left: ["unknown"], right: [], heights: {} }), JSON.stringify({ left: ["figure"], right: [], heights: {} })]) {
      expect(loadShortcuts(raw)).toEqual(defaults());
    }
  });
});
