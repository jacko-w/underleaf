<script setup lang="ts">
import { computed } from "vue";
import { state } from "../lib/store";
import { useWordCount } from "../lib/wordCount";
import Panel from "./Panel.vue";

const count = useWordCount();

const rows = computed(() =>
  count.value
    ? [
        ["Words", count.value.words],
        ["Headings", count.value.headers],
        ["Inline equations", count.value.mathInline],
        ["Display equations", count.value.mathDisplay],
      ]
    : [],
);
</script>

<template>
  <Panel title="Word count" width="24rem">
    <p v-if="!count" class="text-[13px] text-surface-muted">Choose a main document to count words.</p>
    <template v-else>
      <div v-for="[label, value] in rows" :key="label" class="flex justify-between py-0.5 text-[13px]">
        <span>{{ label }}</span>
        <span class="tabular-nums">{{ value.toLocaleString() }}</span>
      </div>
      <p class="mt-3 text-[12px] text-surface-muted">
        Counted from {{ state.mainDocument }} and {{ count.files - 1 }} included file{{ count.files === 2 ? "" : "s" }}.
      </p>
    </template>
  </Panel>
</template>
