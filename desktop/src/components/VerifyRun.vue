<script setup lang="ts">
// One Verify paper request: preview, send, then the report. Used by the dialog and by the
// research panel, which shows the same comparison but cannot apply it.
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { ai, type Prepared } from "../lib/ai";
import type { Attachment } from "../lib/chat";
import { errorMessage } from "../lib/ipc";
import { settings } from "../lib/settings";
import { session, state } from "../lib/store";
import { prepareVerify, saveFirst, sendVerify, verify, type Place } from "../lib/verify";
import AiPreview from "./AiPreview.vue";
import VerifyReport from "./VerifyReport.vue";

const props = defineProps<{ place: Place; sections: string[]; attachments: Attachment[] }>();

const prepared = ref<Prepared>();
const preparing = ref(false);
const running = ref(false);
const sent = ref(false);
const failed = ref("");
const run = computed(() => verify[props.place]);
// The research panel's check goes to whoever the panel's conversation goes to.
const choice = computed(() => settings.aiChoice[props.place === "paper" ? "verify" : "research"]);
// The sources as they are when the preview is built.
let texts: Record<string, string> = {};
let asked: string[] = [];
let revision = 0;

/** A preview is only good for what it was built from. */
function discard() {
  revision++;
  if (!running.value) prepared.value = undefined;
}
watch(() => JSON.stringify([choice.value, props.sections, props.attachments]), discard);

async function preview() {
  discard();
  const built = revision;
  preparing.value = true;
  failed.value = "";
  try {
    await saveFirst();
    const snapshot = Object.fromEntries(Object.entries(state.texts).filter(([path]) => path.endsWith(".tex")));
    const sections = [...props.sections];
    const next = await prepareVerify(sections, props.attachments, choice.value, props.place === "paper");
    if (built !== revision) return;
    prepared.value = next;
    texts = snapshot;
    asked = sections;
    sent.value = false;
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
  verify[props.place] = null;
  const { id, choice: { provider } } = prepared.value;
  try {
    const { report, ...usage } = await sendVerify(id, choice.value);
    if (generation !== session.generation) return;
    verify[props.place] = { provider, report, usage, sections: asked, texts, applied: [], changed: false };
    prepared.value = undefined;
  } catch (error) {
    failed.value = errorMessage(error);
  } finally {
    running.value = false;
  }
}

onBeforeUnmount(() => {
  if (running.value) void ai.cancel();
});

defineExpose({ preview, preparing, running });
</script>

<template>
  <div class="flex flex-col gap-3">
    <p v-if="preparing" role="status" class="text-surface-muted">Building the preview…</p>
    <p v-if="prepared?.withheld" class="text-surface-muted">Some selected sections changed or are only partly included.</p>
    <AiPreview v-if="prepared" :prepared="prepared" :running="running" :sent="sent" @send="send" @stop="ai.cancel()" />
    <p v-if="failed" role="alert" class="text-danger">{{ failed }}</p>
    <VerifyReport v-if="run" :run="run" :apply="place === 'paper'" />
  </div>
</template>
