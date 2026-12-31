<script setup lang="ts">
// A grammar check of chosen sections: preview, send, then accept corrections one at a time.
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { ai, type Prepared, type Usage } from "../lib/ai";
import { acceptSuggestion, dismissSuggestion, jumpToSuggestion } from "../lib/grammarActions";
import { errorMessage } from "../lib/ipc";
import { choiceProblem, PROVIDERS, providers, type Choice } from "../lib/providers";
import { settings } from "../lib/settings";
import { flushSave, session, state } from "../lib/store";
import AiPreview from "./AiPreview.vue";
import Btn from "./Btn.vue";
import Modal from "./Modal.vue";
import ProviderPicker from "./ProviderPicker.vue";
import SectionPicker from "./SectionPicker.vue";

const choice = computed(() => settings.aiChoice.grammar);
const problem = computed(() => providers.list ? choiceProblem(providers.list, choice.value, "grammar") : "");
const provider = computed(() => PROVIDERS[choice.value.provider]);
const sections = ref<string[]>([]);
const prepared = ref<Prepared>();
const usage = ref<Usage>();
const preparing = ref(false);
const running = ref(false);
const sent = ref(false);
const failed = ref("");

/** A preview is only good for what it was built from. */
function discard() {
  if (!running.value) prepared.value = undefined;
}

function chooseSections(_: number, ids: string[]) {
  sections.value = ids;
  discard();
}
watch(choice, discard);
const choose = (next: Choice) => { settings.aiChoice.grammar = next; };

async function preview() {
  preparing.value = true;
  failed.value = "";
  try {
    await flushSave();
    prepared.value = await ai.prepareGrammar(sections.value, choice.value);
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
    const answer = await ai.send(prepared.value.id, choice.value);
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
  state.ui.settingsTab = "ai";
  state.ui.settingsOpen = true;
}

onBeforeUnmount(() => {
  if (running.value) void ai.cancel();
});
</script>

<template>
  <Modal layer own-scroll title="Grammar check" width="34rem" @close="state.ui.grammarOpen = false">
    <div class="flex min-h-0 flex-col gap-3 overflow-y-auto px-5 pb-5 text-[13px]">
      <p class="text-surface-muted">Choose the sections {{ provider.name }} may read.</p>
      <SectionPicker use="ai" class="max-h-52 shrink-0" @change="chooseSections" />
      <div v-if="problem" class="flex flex-col items-start gap-2">
        <p role="alert" class="text-danger">{{ problem }}</p>
        <Btn @click="openSettings">Open Settings</Btn>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <ProviderPicker :choice="choice" place="grammar" :disabled="running" @choose="choose" />
        <Btn :disabled="!providers.list || !!problem || !sections.length || preparing || running" @click="preview">
          Preview
        </Btn>
        <span v-if="!providers.list && !providers.error" role="status" class="text-surface-muted">Checking…</span>
      </div>
      <p v-if="prepared?.withheld" class="text-surface-muted">
        Some selected sections changed or are only partly included.
      </p>
      <AiPreview v-if="prepared" :prepared="prepared" :running="running" :sent="sent" :usage="usage"
        @send="send" @stop="ai.cancel()" />
      <p v-if="providers.error" role="alert" class="text-danger">{{ providers.error }}</p>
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
