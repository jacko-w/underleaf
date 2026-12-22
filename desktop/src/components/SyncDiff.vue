<script setup lang="ts">
import { computed } from "vue";
import { diffLines } from "diff";

const props = defineProps<{ before: string; after: string }>();

const blocks = computed(() => {
  const changes = diffLines(props.before, props.after, { timeout: 200 });
  if (!changes) return;
  return changes.map((change, i) => {
    const { added, removed, value } = change;
    if (added || removed) return { sign: added ? "+" : "−", value };

    // Leave two lines on either side of an edit.
    const lines = value.match(/[^\n]*\n|[^\n]+$/g) ?? [];
    const start = i === 0 ? 0 : 2;
    const end = i === changes.length - 1 ? lines.length : lines.length - 2;
    if (end - start < 4) return { value };
    return {
      value: lines.slice(0, start).join(""),
      folded: lines.slice(start, end).join(""),
      count: end - start,
      tail: lines.slice(end).join(""),
    };
  });
});
</script>

<template>
  <p v-if="before === after" class="text-surface-muted">No text changes against this copy.</p>
  <div v-else-if="blocks" class="comparison">
    <template v-for="(block, i) in blocks" :key="i">
      <pre v-if="block.value" :data-sign="block.sign">{{ block.value }}</pre>
      <details v-if="block.folded">
        <summary class="cursor-pointer py-1.5 text-xs text-surface-muted">{{ block.count }} unchanged lines</summary>
        <pre>{{ block.folded }}</pre>
      </details>
      <pre v-if="block.tail">{{ block.tail }}</pre>
    </template>
  </div>
  <template v-else>
    <p>Comparison timed out. Showing the proposed text in full.</p>
    <pre>{{ after }}</pre>
  </template>
</template>

<style scoped>
pre {
  position:relative;
  margin:0;
  padding-inline:22px 8px;
  white-space:pre-wrap;
  overflow-wrap:anywhere;
  font-size:12px;
  line-height:1.75;
}
pre::before { content:attr(data-sign); position:absolute; left:6px; font-weight:600; }
[data-sign="+"] { background:color-mix(in srgb, var(--action-ink, var(--ol-green)) 11%, transparent); }
[data-sign="−"] { background:color-mix(in srgb, var(--ol-red) 10%, transparent); }
</style>
