<script setup lang="ts">
// A grammar check of chosen sections: preview, send, then accept corrections one at a time.
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import { ai, type AiStatus, type Prepared, type Usage } from "../lib/ai";
import { acceptSuggestion, dismissSuggestion, jumpToSuggestion } from "../lib/grammarActions";
import { errorMessage } from "../lib/ipc";
import { settings } from "../lib/settings";
import { flushSave, session, state } from "../lib/store";
import AiPreview from "./AiPreview.vue";
import Btn from "./Btn.vue";
import Modal from "./Modal.vue";
import SectionPicker from "./SectionPicker.vue";

const status = ref<AiStatus>();
const sections = ref<string[]>([]);
const prepared = ref<Prepared>();
const usage = ref<Usage>();
const preparing = ref(false);
const running = ref(false);
const sent = ref(false);
const failed = ref("");

async function check() {
  try {
    status.value = await ai.status();
  } catch (error) {
    failed.value = errorMessage(error);
  }
}

/** A preview is only good for what it was built from. */
function discard() {
  if (!running.value) prepared.value = undefined;
}

function choose(_: number, ids: string[]) {
  sections.value = ids;
  discard();
}
watch(() => settings.aiModel, discard);
// Settings may have been used to fix the problem.
watch(() => state.ui.settingsOpen, open => { if (!open && status.value?.problem) void check(); });

async function preview() {
  preparing.value = true;
  failed.value = "";
  try {
    await flushSave();
    prepared.value = await ai.prepareGrammar(sections.value, settings.aiModel);
    sent.value = false;
    usage.value = undefined;
  } catch (error) {
    failed.value = errorMessage(error);
  } finally {
    preparing.value = false;
  }
}

async function send() {
  if (!prepared.value || running.value || sent.value) return;
  const generation = session.generation;
  running.value = sent.value = true;
  failed.value = "";
  try {
    const answer = await ai.send(prepared.value.id);
    if (generation !== session.generation) return;
    state.grammar = { suggestions: answer.suggestions, discarded: answer.discarded };
    usage.value = answer;
  } catch (error) {
    failed.value = errorMessage(error);
  } finally {
    running.value = false;
  }
}

function openSettings() {
  state.ui.settingsTab = "claude";
  state.ui.settingsOpen = true;
}

onMounted(check);
onBeforeUnmount(() => {
  if (running.value) void ai.cancel();
});
</script>

<template>
  <Modal layer own-scroll title="Grammar check" width="34rem" @close="state.ui.grammarOpen = false">
    <div class="flex min-h-0 flex-col gap-3 overflow-y-auto px-5 pb-5 text-[13px]">
      <template v-if="status?.problem">
        <p role="alert" class="text-danger">{{ status.problem }}</p>
        <div><Btn @click="openSettings">Open Settings</Btn></div>
      </template>
      <template v-else>
        <p class="text-surface-muted">Choose the sections Claude may read.</p>
        <SectionPicker use="ai" class="max-h-52 shrink-0" @change="choose" />
        <div>
          <Btn :disabled="!status || !sections.length || preparing || running" @click="preview">Preview</Btn>
          <span v-if="!status && !failed" role="status" class="ml-2 text-surface-muted">Checking Claude Code…</span>
        </div>
        <p v-if="prepared?.withheld" class="text-surface-muted">
          Some selected sections changed or are only partly included.
        </p>
        <AiPreview v-if="prepared" :prepared="prepared" :running="running" :sent="sent" :usage="usage"
          @send="send" @stop="ai.cancel()" />
      </template>
      <p v-if="failed" role="alert" class="text-danger">{{ failed }}</p>

      <section v-if="state.grammar" aria-label="Suggestions" class="flex flex-col gap-2">
        <p role="status" class="font-semibold">
          {{ state.grammar.suggestions.length }} {{ state.grammar.suggestions.length === 1 ? "suggestion" : "suggestions" }}
        </p>
        <p v-if="state.grammar.discarded" class="text-surface-muted">
          {{ state.grammar.discarded }} {{ state.grammar.discarded === 1 ? "reply item was" : "reply items were" }}
          discarded as unsafe to apply.
        </p>
        <ul class="flex flex-col gap-2">
          <li v-for="s in state.grammar.suggestions" :key="s.id" class="rounded-xl bg-sidebar-hover p-2.5">
            <button class="font-mono text-[11px] text-surface-muted underline" @click="jumpToSuggestion(s)">{{ s.path }}</button>
            <p class="break-words"><del>{{ s.original }}</del> → <ins>{{ s.replacement || "(remove)" }}</ins></p>
            <p class="break-words text-surface-muted">{{ s.reason }}</p>
            <div class="mt-1.5 flex gap-2">
              <Btn @click="acceptSuggestion(s)">Accept</Btn>
              <Btn @click="dismissSuggestion(s.id)">Dismiss</Btn>
            </div>
          </li>
        </ul>
      </section>
    </div>
  </Modal>
</template>
