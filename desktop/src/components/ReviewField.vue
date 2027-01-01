<script setup lang="ts">
// One growing field for a comment or reply, with the send button in it. What is typed is a draft
// under `draft` in state.reviewDrafts. Send only asks: ReviewDialog.vue confirms and posts.
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { state } from "../lib/state";
import Icon from "./Icon.vue";

const props = defineProps<{ draft: string; label: string; disabled?: boolean }>();
const emit = defineEmits<{ send: []; leave: [] }>();

const input = ref<HTMLTextAreaElement>();
const text = computed({
  get: () => state.reviewDrafts.get(props.draft) ?? "",
  set: value => value.trim() ? state.reviewDrafts.set(props.draft, value) : state.reviewDrafts.delete(props.draft),
});
const ready = computed(() => !props.disabled && !!text.value.trim());

function grow() {
  const el = input.value;
  if (!el) return;
  el.style.height = "0";
  el.style.height = Math.min(182, el.scrollHeight) + "px";
}
watch(text, () => void nextTick(grow));
onMounted(grow);
defineExpose({ focus: () => input.value?.focus({ preventScroll: true }) });
</script>

<template>
  <div class="field">
    <textarea ref="input" v-model="text" rows="1" :aria-label="label" :placeholder="label + '…'"
      @keydown.esc.stop.prevent="$event.isComposing || $event.shiftKey || emit('leave')"
      @keydown.meta.enter.stop.prevent="ready && emit('send')" @keydown.ctrl.enter.stop.prevent="ready && emit('send')" />
    <button type="button" class="send" title="Post… (⌘Return)" aria-label="Post…" :disabled="!ready" @click="emit('send')">
      <Icon name="arrow_upward" :size="20" />
    </button>
  </div>
</template>

<style scoped>
.field { display:flex; align-items:flex-end; gap:4px; margin-top:12px; padding:3px; border-radius:20px; background:var(--field); box-shadow:inset 0 0 0 1px var(--surface-border); }
.field:focus-within { outline:1.5px solid var(--focus); outline-offset:1px; }
.field textarea, .field textarea:focus-visible {
  flex:1; min-width:0; min-height:35px; padding:7px 2px 7px 10px; border:none; outline:none; resize:none;
  background:none; font-size:13px; line-height:21px; scrollbar-width:none;
}
.send {
  display:grid; flex:none; width:31px; height:31px; margin:2px; place-items:center; border-radius:50%;
  color:var(--on-primary); background:var(--primary);
}
.send:hover { background:var(--primary-hover); }
.send:disabled { color:var(--muted-ink); background:var(--hover); }
</style>
