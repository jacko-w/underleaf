import { createSSRApp, h, type Component } from "vue";
import { renderToString } from "vue/server-renderer";
import { afterEach, expect, it, vi } from "vitest";
import { hostKey } from "../lib/host";
import { imagePreview } from "../lib/imagePreview";
import type { Tool } from "../lib/layers";
import { state } from "../lib/state";
import ImagePreview from "./ImagePreview.vue";

/** Renders a tool as its side panel. */
const inPanel = (id: Tool, side: "left" | "right", view: Component) => renderToString(
  createSSRApp({ render: () => h(view) }).provide(hostKey, { id, kind: "panel", side, close() {} }));

afterEach(() => {
  imagePreview.value = null;
  state.tree = [];
  state.ui.fileModal = null;
  state.expanded = {};
  vi.unstubAllGlobals();
});

it("only offers source editing for a manuscript figure", async () => {
  imagePreview.value = { path: "figures/test.png" };
  const file = await inPanel("figure", "right", ImagePreview);
  expect(file).toContain("figures/test.png");
  expect(file).not.toContain("Edit source");
  imagePreview.value = { path: "figures/test.png", edit: vi.fn() };
  expect(await inPanel("figure", "right", ImagePreview)).toContain("Edit source");
});

it("keeps creation and nested file actions inside Files", async () => {
  vi.stubGlobal("window", { matchMedia: () => ({ matches: false }) });
  const Sidebar = (await import("./Sidebar.vue")).default;
  state.tree = [{ path: "plots", name: "plots", isDir: true, children: [
    { path: "plots/a.png", name: "a.png", isDir: false },
  ] }];
  state.expanded.plots = true;
  state.ui.fileModal = "file";
  const html = await inPanel("files", "left", Sidebar);
  expect(html).toContain("Actions for a.png");
  expect(html).toContain("File name");
  expect(html).not.toContain('role="dialog"');
  // New is in the window buttons' row; the name is typed in the tree, not in a prompt above it.
  expect(html.indexOf("panel-bar")).toBeLessThan(html.indexOf("New"));
  expect(html.indexOf("panel-scroll")).toBeLessThan(html.indexOf("File name"));
  expect(html).not.toContain(">Files</button>");
});

it("offers folder access directly and lists recent projects newest first", async () => {
  vi.stubGlobal("window", { matchMedia: () => ({ matches: false }) });
  const ProjectsView = (await import("./ProjectsView.vue")).default;
  const recent = state.recent;
  try {
    state.recent = [];
    const empty = await renderToString(h(ProjectsView));
    expect(empty).toContain("Open folder");
    expect(empty).toContain("Open from Overleaf");
    expect(empty).not.toContain("Search projects");

    state.recent = [
      { root: "/examples/older", name: "Older project", lastOpened: 1 },
      { root: "/examples/newer", name: "Newer project", lastOpened: 2 },
    ];
    const html = await renderToString(h(ProjectsView));
    expect(html).toContain("Actions for Newer project");
    expect(html).toContain("Actions for Older project");
    expect(html.indexOf("Newer project")).toBeLessThan(html.indexOf("Older project"));
    expect(html).toContain("/examples/newer");
  } finally {
    state.recent = recent;
  }
});
