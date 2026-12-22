import { h } from "vue";
import { renderToString } from "vue/server-renderer";
import { afterEach, expect, it, vi } from "vitest";
import { imagePreview } from "../lib/imagePreview";
import { state } from "../lib/state";
import ImagePreview from "./ImagePreview.vue";

afterEach(() => {
  imagePreview.value = null;
  state.tree = [];
  state.ui.fileModal = null;
  state.expanded = {};
  vi.unstubAllGlobals();
});

it("only offers source editing for a manuscript figure", async () => {
  imagePreview.value = { path: "figures/test.png" };
  const file = await renderToString(h(ImagePreview));
  expect(file).toContain("figures/test.png");
  expect(file).not.toContain("Edit source");
  imagePreview.value = { path: "figures/test.png", edit: vi.fn() };
  expect(await renderToString(h(ImagePreview))).toContain("Edit source");
});

it("keeps creation and nested file actions inside Files", async () => {
  vi.stubGlobal("window", { matchMedia: () => ({ matches: false }) });
  const Sidebar = (await import("./Sidebar.vue")).default;
  state.tree = [{ path: "plots", name: "plots", isDir: true, children: [
    { path: "plots/a.png", name: "a.png", isDir: false },
  ] }];
  state.expanded.plots = true;
  state.ui.fileModal = "file";
  const html = await renderToString(h(Sidebar, { compact: true }));
  expect(html).toContain("Actions for a.png");
  expect(html).toContain("File name");
  expect(html).not.toContain('role="dialog"');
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
