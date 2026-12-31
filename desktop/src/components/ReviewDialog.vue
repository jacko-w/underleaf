<script setup lang="ts">
import { draftKey } from "../lib/review";
import { state } from "../lib/state";
import { computed, onMounted, ref, watch } from "vue";
import { overleaf, type OverleafError, type ReviewAction } from "../lib/overleaf";
import Btn from "./Btn.vue";
import Modal from "./Modal.vue";

const props = defineProps<{ action: ReviewAction; quote: string; change?: "insert" | "delete"; projectId: string }>();
const emit = defineEmits<{ close: []; submitted: [action: ReviewAction] }>();

const labels = {
  add: "Post comment",
  reply: "Post reply",
  resolve: "Resolve thread",
  reopen: "Reopen thread",
  accept: "Accept change",
  reject: "Reject change",
};
const label = labels[props.action.kind];
const keepText = props.change === "insert" ? props.action.kind === "accept" : props.action.kind === "reject";
const writing = "body" in props.action;
const paused = computed(() => !!state.incognito);
const input = ref<HTMLTextAreaElement>();
const key = draftKey(props.projectId, props.action);
const body = ref(state.reviewDrafts.get(key) ?? "");
watch(body, text => {
  if (text.trim()) state.reviewDrafts.set(key, text);
  else state.reviewDrafts.delete(key);
}, { flush: "sync" });

function cancel() {
  state.reviewDrafts.delete(key);
  emit("close");
}
const sending = ref(false);
const error = ref<OverleafError>();
onMounted(() => input.value?.focus());

async function submit() {
  if (paused.value || sending.value || (writing && !body.value.trim())) return;
  sending.value = true;
  try {
    if (error.value?.kind === "signInRequired") {
      await overleaf.signIn();
      error.value = undefined;
      return;
    }
    const action = props.action;
    const payload = "body" in action ? { ...action, body: body.value.trim() } : action;
    await overleaf.applyReview(props.projectId, payload);
    state.reviewDrafts.delete(key);
    emit("submitted", payload);
  } catch (reason) {
    error.value = reason as OverleafError;
  } finally {
    sending.value = false;
  }
}
</script>

<template>
  <Modal layer :title="paused ? 'Draft for later' : label + ' on Overleaf'" @close="!sending && emit('close')">
    <div class="space-y-3 px-5 py-4 text-[14px]">
      <blockquote class="max-h-36 overflow-auto border-l-2 border-accent pl-3 font-mono text-[13px] whitespace-pre-wrap [overflow-wrap:anywhere]">{{ quote }}</blockquote>
      <textarea
        v-if="writing"
        ref="input"
        v-model="body"
        :disabled="sending"
        rows="4"
        :aria-label="action.kind === 'add' ? 'Comment' : 'Reply'"
        :placeholder="action.kind === 'add' ? 'Write a comment…' : 'Write a reply…'"
        class="w-full rounded-xl bg-sidebar-hover p-3 focus:outline-1 focus:outline-current"
        @keydown.meta.enter.stop
        @keydown.ctrl.enter.stop
      />
      <p v-if="paused" role="status">Incognito editing is on. Drafts stay on this Mac and are never posted automatically.</p>
      <p v-else-if="change">
        This will {{ keepText ? "keep the quoted text in" : "remove the quoted text from" }} the shared document on Overleaf.
        Your local copy will stay unchanged.
      </p>
      <p v-else class="text-surface-muted">Posting shares this with collaborators. Closing keeps your draft on this Mac.</p>
      <div v-if="error" role="alert" class="rounded bg-warning-light p-3">
        <span v-if="error.kind === 'selectionMismatch'">The selection differs from Overleaf. Sync your edits, then select the passage again. Nothing was posted.</span>
        <span v-else-if="error.kind === 'signInRequired'">Your session expired. Sign in, then confirm again.</span>
        <span v-else-if="error.kind === 'unlinked' || error.kind === 'noProject'">The project link changed. Reopen the review panel.</span>
        <span v-else>Couldn’t confirm the update. Check Overleaf before trying again.</span>
      </div>
    </div>
    <template #footer>
      <Btn :disabled="sending" @click="cancel">{{ writing && body.trim() ? "Discard draft" : "Cancel" }}</Btn>
      <Btn v-if="paused && writing" variant="primary" :disabled="!body.trim()" @click="emit('close')">Keep draft</Btn>
      <Btn v-else-if="!paused" :variant="action.kind === 'reject' ? 'danger' : 'primary'" :disabled="sending || (writing && !body.trim())" @click="submit">
        {{ sending ? "Please wait…" : error?.kind === "signInRequired" ? "Sign in" : label }}
      </Btn>
    </template>
  </Modal>
</template>
