<script setup lang="ts">
defineProps<{ title: string; layer?: boolean }>();
defineEmits<{ close: [] }>();
</script>

<template>
  <div class="mx-1 mb-2 rounded-2xl bg-sidebar-hover p-3 text-[13px]" @keydown.esc.stop.prevent="$emit('close')">
    <div class="truncate text-xs text-sidebar-muted" :title="title">{{ title }}</div>
    <slot />
    <div class="flex justify-end gap-2"><slot name="footer" /></div>
  </div>
</template>
