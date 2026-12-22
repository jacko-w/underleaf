<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { countWords, type WordCount } from "../lib/latex";
import { state } from "../lib/store";

const count = ref<WordCount | null>(null);
let timer: ReturnType<typeof setTimeout> | undefined;

function recompute() {
  count.value = state.mainDocument ? countWords(state.mainDocument, state.texts) : null;
}

watch(() => state.mainDocument, () => {
  clearTimeout(timer);
  recompute();
}, { immediate: true });

// Re-counting every included file on each keystroke stalls typing when the panel is pinned open.
watch(() => [state.content, ...Object.values(state.texts)], () => {
  clearTimeout(timer);
  timer = setTimeout(recompute, 250);
});

onBeforeUnmount(() => clearTimeout(timer));

const rows = computed(() =>
  count.value
    ? [
        ["Total Words", count.value.words],
        ["Headers", count.value.headers],
        ["Math Inline", count.value.mathInline],
        ["Math Display", count.value.mathDisplay],
      ]
    : [],
);
</script>

<template>
  <div class="px-5 py-4">
    <p v-if="!count" class="text-[13px] text-surface-muted">Choose a main document to count words.</p>
    <template v-else>
      <div v-for="[label, value] in rows" :key="label" class="flex justify-between border-b border-surface-border py-2 text-[14px] last:border-0">
        <span class="font-semibold">{{ label }}:</span>
        <span class="tabular-nums">{{ value.toLocaleString() }}</span>
      </div>
      <p class="mt-3 text-[12px] text-surface-muted">
        Counted from {{ state.mainDocument }} and {{ count.files - 1 }} included file{{ count.files === 2 ? "" : "s" }}.
      </p>
    </template>
  </div>
</template>
