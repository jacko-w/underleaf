<script setup lang="ts">
import { dismissToast, state } from "../lib/store";
import Icon from "./Icon.vue";
</script>

<template>
  <div class="pointer-events-none fixed bottom-4 left-1/2 z-[200] flex -translate-x-1/2 flex-col items-center gap-2">
    <div
      v-for="t in state.toasts"
      :key="t.id"
      class="pointer-events-auto flex w-max max-w-[min(36rem,90vw)] items-start gap-2 rounded-2xl bg-surface/95 px-4 py-3 text-[13px] text-surface-fg shadow-lg backdrop-blur-md"
      :role="t.kind === 'error' ? 'alert' : 'status'"
    >
      <Icon :class="t.kind === 'error' ? 'text-danger' : 'text-accent'" :name="t.kind === 'error' ? 'error' : t.kind === 'success' ? 'check_circle' : 'info'" :size="18" />
      <span class="flex-1 break-words">{{ t.message }}</span>
      <button aria-label="Dismiss" class="opacity-70 hover:opacity-100" @click="dismissToast(t.id)"><Icon name="close" :size="16" /></button>
    </div>
  </div>
</template>
