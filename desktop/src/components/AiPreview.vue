<script setup lang="ts">
// Shows exactly what would be sent, and to whom. Nothing goes until Send is clicked.
import { computed } from "vue";
import type { Prepared, Usage } from "../lib/ai";
import { choiceLabel, PROVIDERS, providers } from "../lib/providers";
import Btn from "./Btn.vue";

const props = defineProps<{ prepared: Prepared; running: boolean; sent: boolean; usage?: Usage }>();
const emit = defineEmits<{ send: []; stop: [] }>();
const provider = computed(() => PROVIDERS[props.prepared.choice.provider]);
</script>

<template>
  <div class="flex flex-col gap-2">
    <h3 class="font-semibold">Instructions</h3>
    <pre tabindex="0" aria-label="Instructions" class="preview max-h-28">{{ prepared.instructions }}</pre>
    <h3 class="font-semibold">Text</h3>
    <pre tabindex="0" aria-label="Text to send" class="preview max-h-44">{{ prepared.input }}</pre>
    <p class="text-surface-muted">About {{ prepared.estimatedTokens.toLocaleString() }} tokens · {{ choiceLabel(providers.list, prepared.choice) }}</p>
    <div class="flex items-center gap-2">
      <Btn v-if="running" @click="emit('stop')">Stop</Btn>
      <Btn v-else variant="primary" :disabled="sent" @click="emit('send')">Send to {{ provider.name }}</Btn>
      <span v-if="running" role="status" class="text-surface-muted">Waiting for {{ provider.name }}…</span>
    </div>
    <p v-if="usage">Used {{ usage.inputTokens.toLocaleString() }} input and {{ usage.outputTokens.toLocaleString() }} output tokens.</p>
    <p class="text-[12px] text-surface-muted">{{ provider.adds }}</p>
  </div>
</template>

<style scoped>
.preview {
  flex:none; overflow:auto; white-space:pre-wrap; overflow-wrap:anywhere;
  border-radius:10px; padding:8px; background:var(--sidebar-hover); font:11.5px/1.5 Menlo, monospace;
}
</style>
