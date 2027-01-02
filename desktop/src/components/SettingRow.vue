<script setup lang="ts">
defineProps<{ label: string; hint?: string }>();
</script>

<template>
  <label class="list-row justify-between">
    <span>
      <span class="block whitespace-nowrap">{{ label }}</span>
      <span v-if="hint" class="block text-[12px] text-surface-muted">{{ hint }}</span>
    </span>
    <span class="flex min-w-0 items-center justify-end"><slot /></span>
  </label>
</template>
