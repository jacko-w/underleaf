import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  available, clearDesk, closeTool, desk, isOpen, layoutNow, leavePanel, openTool, resetDesk, resizeDesk, savePrefs,
  scene, setBack, setBadge, setLayers, setLayout, showSource, toggleTool,
} from "./desk";
import { dropDraft, moveDrafts, useDraft } from "./drafts";
import { defaults, moveTool } from "./layers";
import { currentPopover, joinQueue } from "./overlay";
import { state } from "./state";

beforeEach(() => {
  vi.stubGlobal("document", { activeElement: null });
  state.info = { root: "/sample", overleafName: "Sample" } as typeof state.info;
  state.incognito = null;
  setLayers(true);
  desk.prefs = defaults();
  resizeDesk(1512, 982);
});
afterEach(() => {
  resetDesk();
  state.info = null;
  vi.unstubAllGlobals();
});

it("keeps one panel a side, and both sides in a wide window", () => {
  openTool("files");
  openTool("review");
  openTool("pdf");
  expect([desk.left, desk.right]).toEqual(["review", "pdf"]);
  toggleTool("review");
  expect([desk.left, desk.right]).toEqual([null, "pdf"]);
  clearDesk();
  expect([desk.left, desk.right]).toEqual([null, null]);
});

it("gives a compact window to one panel, and its place back after the PDF", () => {
  resizeDesk(1100, 900);
  openTool("review");
  openTool("pdf");
  expect([desk.left, desk.right, scene.value.cover]).toEqual([null, "pdf", "right"]);
  closeTool("pdf");
  expect([desk.left, desk.right]).toEqual(["review", null]);
  // Any other choice stays.
  openTool("ask");
  closeTool("ask");
  expect([desk.left, desk.right]).toEqual([null, null]);
});

it("keeps the PDF when the window narrows, and uncovers the text when asked", () => {
  openTool("files");
  openTool("pdf");
  resizeDesk(1100, 900);
  expect([desk.left, desk.right, layoutNow()]).toEqual([null, "pdf", "pdf"]);
  showSource();
  expect([desk.right, layoutNow()]).toEqual(["pdf", "split"]);
  setLayout("editor");
  expect([desk.left, layoutNow()]).toEqual(["files", "editor"]);
});

it("gives a figure the window and brings back what it displaced", () => {
  openTool("files");
  openTool("pdf");
  closeTool("pdf");
  openTool("figure");
  expect([desk.left, desk.right]).toEqual([null, "figure"]);
  expect(scene.value.rw).toBeGreaterThan(600);
  closeTool("figure");
  expect([desk.left, desk.right]).toEqual(["files", null]);
});

it("opens small tools in the popover, on top of no other", () => {
  openTool("files");
  openTool("grammar", { quiet: true });
  expect(desk.left).toBe("files");
  expect(currentPopover.value?.tool).toBe("grammar");
  openTool("words");
  expect([isOpen("grammar"), isOpen("words")]).toEqual([false, true]);
  openTool("review");
  expect(currentPopover.value).toBeUndefined();
});

it("keeps Sync on its side during a pause, with Incognito beside its own circle", () => {
  state.incognito = { state: "private" } as typeof state.incognito;
  openTool("sync");
  openTool("incognito", { quiet: true });
  expect([desk.left, currentPopover.value?.tool]).toEqual(["sync", "incognito"]);
});

it("only offers what the project can use, and waits for a decision", () => {
  const { leave } = joinQueue();
  openTool("files");
  expect(desk.left).toBeNull();
  leave();
  state.info = { root: "/sample", overleafName: null } as typeof state.info;
  openTool("review");
  expect([available("review"), desk.left]).toEqual([false, null]);
  state.info = null;
  expect([available("overleaf"), available("settings"), available("files")]).toEqual([true, true, false]);
});

it("moves a panel with its shortcut", () => {
  openTool("pdf");
  savePrefs(moveTool(desk.prefs, "pdf", "left"));
  expect([desk.left, desk.right]).toEqual(["pdf", null]);
});

it("steps back before it closes a panel", () => {
  openTool("settings");
  let steps = 0;
  const off = setBack("settings", () => { steps++; off(); });
  leavePanel();
  expect([steps, desk.left]).toEqual([1, "settings"]);
  leavePanel();
  expect(desk.left).toBeNull();
  expect(leavePanel()).toBe(false);
});

it("counts on a shortcut until there is nothing left", () => {
  setBadge("review", 7, "7 open comments");
  expect(desk.badges.review).toEqual({ count: 7, label: "7 open comments" });
  setBadge("review", 0);
  expect(desk.badges.review).toBeUndefined();
});

it("routes the same calls to Classic's columns and its one dialog", () => {
  setLayers(false);
  openTool("ask");
  expect(isOpen("ask")).toBe(true);
  openTool("files");
  expect([isOpen("files"), isOpen("ask")]).toEqual([true, false]);
  openTool("settings");
  openTool("history");
  expect(desk.dialog).toBe("history");
  closeTool("history");
  expect(desk.dialog).toBeNull();
  setLayout("editor");
  openTool("pdf");
  expect(layoutNow()).toBe("split");
});

it("keeps drafts for their project until they are used", () => {
  const draft = useDraft("question", () => "");
  draft.value = "unsent";
  expect(useDraft("question", () => "").value).toBe("unsent");
  state.info = { root: "/renamed", overleafName: null } as typeof state.info;
  expect(useDraft("question", () => "").value).toBe("");
  dropDraft("question");
  moveDrafts("/sample");
  expect(useDraft("question", () => "").value).toBe("unsent");
  dropDraft("question");
  expect(useDraft("question", () => "").value).toBe("");
});
