import { h } from "vue";
import { renderToString } from "vue/server-renderer";
import { expect, it } from "vitest";
import SyncDiff from "./SyncDiff.vue";

it("folds distant lines and keeps both sides of an edit visible", async () => {
  const prefix = "first\n2\n3\n4\n5\n6\n";
  const suffix = "7\n8\n9\n10\n11\nlast\n";
  const html = await renderToString(h(SyncDiff, {
    before: prefix + "old\n" + suffix,
    after: prefix + "new\n" + suffix,
  }));
  expect(html.match(/4 unchanged lines/g)).toHaveLength(2);
  expect(html).toContain("first");
  expect(html).toContain("last");
  const visible = html.replace(/<details.*?<\/details>/gs, "");
  expect(visible).toContain("5\n6\n");
  expect(visible).toContain("7\n8\n");
  expect(visible).toContain("old");
  expect(visible).toContain("new");
  expect(visible).not.toContain("first");
});

it("summarises an identical copy", async () => {
  const html = await renderToString(h(SyncDiff, { before: "same", after: "same" }));
  expect(html).toContain("No text changes");
});
