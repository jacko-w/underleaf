<script setup lang="ts">
// The one place that writes to the Overleaf review, and only when its button is pressed.
import { computed, ref } from "vue";
import type { OverleafError, ReviewAction } from "../lib/overleaf";
import { overleaf } from "../lib/overleaf";
import { post } from "../lib/reviews";
import { state } from "../lib/state";
import Btn from "./Btn.vue";
import Decision from "./Decision.vue";

const props = defineProps<{ action: ReviewAction; quote: string; path: string; author?: string; change?: "insert" | "delete"; draft?: string }>();
const emit = defineEmits<{ close: []; done: [action: ReviewAction] }>();

const words = {
  add: ["Post comment to Overleaf?", "Post comment"],
  reply: ["Post reply to Overleaf?", "Post reply"],
  resolve: ["Resolve this thread on Overleaf?", "Resolve"],
  reopen: ["Reopen this thread on Overleaf?", "Reopen"],
  accept: ["Accept this change on Overleaf?", "Accept"],
  reject: ["Reject this change on Overleaf?", "Reject"],
};
const [title, label] = words[props.action.kind];
const body = "body" in props.action ? props.action.body : "";
const keepText = (props.change === "insert") === (props.action.kind === "accept");
const paused = computed(() => !!state.incognito);
const sending = ref(false);
const error = ref<OverleafError>();

async function submit() {
  if (paused.value || sending.value) return;
  sending.value = true;
  try {
    if (error.value?.kind === "signInRequired") {
      await overleaf.signIn();
      error.value = undefined;
      return;
    }
    await post(props.action, props.draft);
    emit("done", props.action);
  } catch (reason) {
    error.value = reason as OverleafError;
  } finally {
    sending.value = false;
  }
}
</script>

<template>
  <Decision :title="title" @close="!sending && emit('close')">
    <p v-if="body" class="body">{{ body }}</p>
    <p class="target">
      <template v-if="author">{{ author }}, on </template><template v-else>On </template>“<span class="quote">{{ quote.trim() }}</span>”
      in {{ path }}, {{ state.info?.overleafName }}.
    </p>
    <p v-if="change">This {{ keepText ? "keeps the text in" : "removes the text from" }} the shared document. Your local copy stays as it is.</p>
    <p v-if="paused" role="alert" class="problem">Incognito is on, so nothing was sent.</p>
    <p v-else-if="error" role="alert" class="problem">
      <template v-if="error.kind === 'selectionMismatch'">The passage differs from Overleaf. Sync your edits, then select it again. Nothing was posted.</template>
      <template v-else-if="error.kind === 'signInRequired'">Your session expired. Sign in, then confirm again.</template>
      <template v-else-if="error.kind === 'unlinked' || error.kind === 'noProject'">The project link changed, so nothing was sent. Open Review again.</template>
      <template v-else-if="error.kind === 'incognito'">The review is no longer up to date, so nothing was sent.</template>
      <template v-else>Couldn’t confirm the update. Check Overleaf before trying again.</template>
    </p>
    <template #actions>
      <Btn autofocus :disabled="sending" @click="emit('close')">Cancel</Btn>
      <Btn :variant="action.kind === 'reject' ? 'danger' : 'primary'" :disabled="sending || paused" @click="submit">
        {{ sending ? "Please wait…" : error?.kind === "signInRequired" ? "Sign in" : label }}
      </Btn>
    </template>
  </Decision>
</template>

<style scoped>
.body { max-height:40vh; overflow:auto; white-space:pre-wrap; }
.target { color:var(--muted-ink); font-size:13px; }
.quote { display:-webkit-inline-box; max-width:100%; overflow:hidden; vertical-align:bottom; -webkit-box-orient:vertical; -webkit-line-clamp:3; }
.problem { padding:10px 12px; border-radius:12px; background:var(--mark); }
</style>
