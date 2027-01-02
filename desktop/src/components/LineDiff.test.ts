import { h } from "vue";
import { renderToString } from "vue/server-renderer";
import { expect, it } from "vitest";
import LineDiff from "./LineDiff.vue";

const prefix = "first\n2\n3\n4\n5\n6\n";
const suffix = "7\n8\n9\n10\n11\nlast\n";
const render = async (props: InstanceType<typeof LineDiff>["$props"]) =>
  (await renderToString(h(LineDiff, props))).replace(/<!--.*?-->/g, "");
/** Number, sign and text of every line. */
const rows = (html: string) => [...html.matchAll(/class="number"[^>]*>(\d+)<\/span><span class="sign"[^>]*>(.?)<\/span><\w+ class="text"[^>]*>(.*?)<\/(?:span|ins|del)>/g)]
  .map(([, number, sign, text]) => `${number}${sign} ${text.replace(/<.*?>/g, "")}`);

it("numbers the lines around an edit and folds the distant ones", async () => {
  const html = await render({ before: prefix + "old\n" + suffix, after: prefix + "new\n" + suffix });
  expect(rows(html)).toEqual(["5 5", "6 6", "7− old", "7+ new", "8 7", "9 8"]);
  expect(html.match(/4 unchanged lines/g)).toHaveLength(2);
  expect(html.match(/data-change/g)).toHaveLength(1);
});

it("keeps the lines beside whatever follows, and continues the numbering", async () => {
  const html = await render({ before: prefix, after: prefix, beforeLine: 20, afterLine: 30, below: true });
  expect(rows(html)).toEqual(["34 5", "35 6"]);
});

it("marks the words that changed in a line, but not a line that was rewritten", async () => {
  const some = await render({ before: "We measured the effect in two regions.\n", after: "We measured the effect in three regions.\n" });
  expect([...some.matchAll(/<mark[^>]*>(.*?)<\/mark>/g)].map(m => m[1])).toEqual(["two", "three"]);
  expect(await render({ before: "Nothing in common\n", after: "Wholly different text\n" })).not.toContain("<mark");
});
