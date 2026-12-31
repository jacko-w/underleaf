import { expect, it } from "vitest";
import { defaults, loadShortcuts, moveTool, panelPosition, pitch, workspace } from "./layers";

it("keeps the same source width and position when opening overlays", () => {
  for (const width of [900, 1280, 1440, 1920]) {
    const empty = workspace(width, 700, defaults(), [], true);
    const desk = workspace(width, 700, defaults(), ["files", "review", "pdf"], true);
    expect(desk.left).toBe(empty.left);
    expect(desk.page).toBe(empty.page);
    for (const col of desk.columns) {
      for (const id of col.ids) {
        const panel = panelPosition(col, id, 700, false);
        expect(panel.x).toBeGreaterThanOrEqual(0);
        expect(panel.x + panel.width).toBeLessThanOrEqual(width);
      }
    }
    expect(desk.columns[0].outside).toBe(width >= 1440 ? "files" : undefined);
  }
});

it("moves Files and Review without resizing them, even with a PDF open", () => {
  for (const width of [900, 1142, 1280, 1432, 1440, 1512, 1920]) {
    for (const id of ["files", "review"] as const) {
      const layout = (priority?: typeof id | "pdf") => {
        const desk = workspace(width, 800, defaults(), [id, "pdf"], true, priority);
        return panelPosition(desk.columns[0], id, 800, priority === id);
      };
      const normal = layout();
      const prioritised = layout(id);
      expect(prioritised.width).toBe(normal.width);
      expect(layout("pdf").width).toBe(normal.width);
      if (normal.outside) expect(prioritised.x).toBe(normal.x);
    }
  }
});

it("makes room on either side without changing the writing width", () => {
  const right = workspace(1280, 800, defaults(), ["pdf"], true, "pdf");
  const prefs = moveTool(defaults(), "pdf", "left", 0);
  const left = workspace(1280, 800, prefs, ["pdf"], true, "pdf");
  expect(left.left).toBeGreaterThan(right.left);
  expect(right.page).toBe(left.page);
  expect(left.columns[0].ids).toEqual(["pdf", "files", "review"]);
  expect(panelPosition(left.columns[0], "pdf", 800, true).outside).toBe(true);
});

it("keeps groups on screen and preserves hidden and unlinked preferences", () => {
  const prefs = moveTool(defaults(), "files", "hidden");
  prefs.heights.left = 0.95;
  const saved = loadShortcuts(JSON.stringify(prefs));
  expect(workspace(900, 560, saved, [], false).columns[0].ids).toEqual([]);
  const group = workspace(900, 560, saved, ["files"], true).columns[0];
  expect(group.ids).toEqual(["review", "files"]);
  expect(group.y + pitch).toBeLessThan(560);
  expect(saved.left).toEqual(["review"]);
  expect(loadShortcuts("broken")).toEqual(defaults());
});

it("keeps shortcuts saved before Research existed and opens it beside them", () => {
  const old = JSON.stringify({ left: ["review", "files"], right: ["pdf", "grammar"], heights: { left: 0.3 } });
  const saved = loadShortcuts(old);
  expect(JSON.stringify(saved)).toBe(old);
  expect(workspace(1440, 800, saved, ["research"], false).columns[0].ids).toEqual(["files", "research"]);
  const pinned = moveTool(saved, "research", "right");
  expect(loadShortcuts(JSON.stringify(pinned)).right).toEqual(["pdf", "grammar", "research"]);
});
