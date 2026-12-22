<script setup lang="ts">
defineProps<{ label: string; hint?: string }>();
</script>

<template>
  <label class="flex items-center justify-between gap-3 py-3">
    <div class="min-w-0">
      <div class="text-[13.5px] font-medium">{{ label }}</div>
      <div v-if="hint" class="mt-0.5 text-[12px] text-surface-muted">{{ hint }}</div>
    </div>
    <div class="shrink-0"><slot /></div>
  </label>
</template>
