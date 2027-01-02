<script setup lang="ts">
// One stretch of an answer, as paragraphs, lists and code, with its citations as links.
import { computed, h } from "vue";
import { blocks, type Part } from "../lib/answer";
import type { Segment, Target } from "../lib/chat";

const props = defineProps<{ segments: Segment[]; provider: string }>();
const emit = defineEmits<{ open: [target: Target, at: number] }>();
const content = computed(() => blocks(props.segments));

/** `[code/a.py:3-5]` as `a.py · 3–5`, and `[section: Methods]` as `Methods`. */
function citation(text: string) {
  const inside = text.slice(1, -1).replaceAll("`", "");
  const section = /^section:\s*(.*)$/i.exec(inside);
  return section ? section[1] : inside.replace(/^.*\//, "")
    .replace(/:(\d+)(?:\s*[-–]\s*(\d+))?$/, (_, from, to) => ` ·\u00a0${from}${to && to !== from ? `–${to}` : ""}`);
}

/** Bold and code. */
const styled = (text: string) => text.split(/(\*\*[^*\n]+\*\*|`[^`\n]+`)/)
  .map(run => run.startsWith("**") && run.length > 4 ? h("strong", run.slice(2, -2))
    : run.startsWith("`") && run.length > 2 ? h("code", run.slice(1, -1)) : run);

function piece({ text, cite }: Part) {
  if (!cite) return styled(text);
  const { target, verified } = cite.cite;
  // A link, which wraps with the sentence; a button would not.
  if (target) {
    return h("a", {
      href: "#", class: "cite", title: `Open ${text.slice(1, -1)}`,
      onClick: (event: Event) => { event.preventDefault(); emit("open", target, cite.at); },
    }, `${citation(text)}\u2060↗`);
  }
  return h("span", { class: "unopened", title: verified ? undefined : `${props.provider} did not read this` },
    [citation(text), verified ? null : h("span", { class: "text-danger" }, "\u00a0(not verified)")]);
}

const Line = ({ parts }: { parts: Part[] }) => parts.map(piece);
Line.props = ["parts"];
</script>

<template>
  <div class="answer">
    <template v-for="(block, b) in content" :key="b">
      <pre v-if="block.kind === 'code'" tabindex="0" class="code">{{ block.text }}</pre>
      <component :is="block.ordered ? 'ol' : 'ul'" v-else-if="block.kind === 'list'"
        :start="block.ordered ? block.start : undefined" :class="block.ordered ? 'list-decimal' : 'list-disc'">
        <li v-for="(item, i) in block.items" :key="i" :class="{ 'ml-4': item.nested }"><Line :parts="item.parts" /></li>
      </component>
      <p v-else class="whitespace-pre-line" :class="{ 'font-semibold': block.kind === 'heading' }"><Line :parts="block.parts" /></p>
    </template>
  </div>
</template>

<style scoped>
.answer { display:flex; flex-direction:column; gap:8px; }
ul, ol { display:flex; flex-direction:column; gap:3px; padding-left:18px; }
li::marker { color:var(--surface-muted); }
.answer :deep(.cite) { font-size:12.5px; font-weight:500; color:var(--action-ink, var(--ol-green)); }
.answer :deep(.cite:hover) { text-decoration:underline; }
.answer :deep(.unopened) { color:var(--surface-muted); }
.answer :deep(code) { font:12px Menlo, monospace; }
.code {
  overflow:auto; white-space:pre-wrap; overflow-wrap:anywhere; border-radius:10px; padding:8px;
  background:var(--surface-hover); font:11.5px/1.5 Menlo, monospace;
}
</style>
