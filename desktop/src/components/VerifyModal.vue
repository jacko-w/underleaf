<script setup lang="ts">
// Build/Verify paper: links to results, and a check of chosen sections against them.
import { computed, onMounted, ref, watch } from "vue";
import { research, type Attached, type Attachment, type Folder } from "../lib/chat";
import { errorMessage } from "../lib/ipc";
import { choiceProblem, PROVIDERS, providers, type Choice } from "../lib/providers";
import { settings } from "../lib/settings";
import { compile, diagnostics, state } from "../lib/store";
import { saveFirst } from "../lib/verify";
import AttachmentPicker from "./AttachmentPicker.vue";
import Btn from "./Btn.vue";
import Icon from "./Icon.vue";
import LinkedResults from "./LinkedResults.vue";
import Modal from "./Modal.vue";
import ProviderPicker from "./ProviderPicker.vue";
import SectionPicker from "./SectionPicker.vue";
import VerifyRun from "./VerifyRun.vue";

const tab = ref<"verify" | "links">("verify");
const choice = computed(() => settings.aiChoice.verify);
const problem = computed(() => providers.list ? choiceProblem(providers.list, choice.value, "verify") : "");
const choose = (next: Choice) => { settings.aiChoice.verify = next; };
const sections = ref<string[]>([]);
const attached = ref<Attached[]>([]);
const folders = ref<Folder[]>([]);
const building = ref(false);
const buildErrors = ref<string[]>([]);
const failed = ref("");
const request = ref<InstanceType<typeof VerifyRun>>();
const values = computed(() => attached.value.map(a => a.value));

watch(sections, () => { buildErrors.value = []; });

function chooseSections(_: number, ids: string[]) {
  if (ids.join() !== sections.value.join()) sections.value = ids;
}

function attach(label: string, value: Attachment) {
  attached.value.push({ label, value });
}

/** Compiles as Compile does, then builds the preview if there were no errors. */
async function build() {
  building.value = true;
  buildErrors.value = [];
  failed.value = "";
  try {
    await saveFirst();
    const waiting = async () => {
      while (state.compiling) await new Promise(resolve => setTimeout(resolve, 100));
    };
    await waiting();
    await compile(true);
    await waiting();
    if (state.compileError || !state.result?.success) {
      const found = diagnostics().errors.map(e => (e.line ? `${e.file ?? ""}:${e.line} ` : "") + e.message);
      buildErrors.value = state.compileError ? [state.compileError] : found.length ? found : ["The build failed."];
    } else {
      await request.value?.preview();
    }
  } catch (error) {
    failed.value = errorMessage(error);
  } finally {
    building.value = false;
  }
}

function anyway() {
  buildErrors.value = [];
  void request.value?.preview();
}

function openSettings() {
  state.ui.settingsTab = "ai";
  state.ui.settingsOpen = true;
}

onMounted(async () => {
  try {
    folders.value = await research.folders();
  } catch (error) {
    failed.value = errorMessage(error);
  }
});
</script>

<template>
  <Modal layer own-scroll title="Build/Verify paper" width="42rem" @close="state.ui.verifyOpen = false">
    <div class="flex gap-1 px-5 pb-2 text-[13px]" role="tablist">
      <button role="tab" class="tab" :aria-selected="tab === 'verify'" @click="tab = 'verify'">Verify</button>
      <button role="tab" class="tab" :aria-selected="tab === 'links'" @click="tab = 'links'">Linked results</button>
    </div>
    <div class="min-h-0 overflow-y-auto px-5 pb-5 text-[13px]">
      <LinkedResults v-if="tab === 'links'" />
      <!-- Kept while the other tab shows, so a request in progress is not stopped. -->
      <div v-show="tab === 'verify'" class="flex flex-col gap-3">
        <p class="text-surface-muted">
          Choose the sections {{ PROVIDERS[choice.provider].name }} may read. It matches numbers to your linked
          results; Underleaf compares the values.
        </p>
        <SectionPicker use="ai" class="max-h-52 shrink-0" @change="chooseSections" />
        <AttachmentPicker :folders="folders" @attach="attach" />
        <ul v-if="attached.length" aria-label="Attachments" class="flex flex-col gap-1">
          <li v-for="(item, i) in attached" :key="i" class="flex items-center gap-2">
            <span class="min-w-0 flex-1 truncate font-mono text-[11px]">{{ item.label }}</span>
            <button :aria-label="`Remove ${item.label}`" @click="attached.splice(i, 1)"><Icon name="close" :size="14" /></button>
          </li>
        </ul>
        <div v-if="problem" class="flex flex-col items-start gap-2">
          <p role="alert" class="text-danger">{{ problem }}</p>
          <Btn @click="openSettings">Open Settings</Btn>
        </div>
        <div class="flex flex-wrap items-center gap-2">
          <ProviderPicker :choice="choice" place="verify" :disabled="building || request?.running" @choose="choose" />
          <Btn :disabled="!providers.list || !!problem || !sections.length || building || request?.preparing || request?.running"
            @click="build">
            Build and preview
          </Btn>
          <span v-if="building" role="status" class="text-surface-muted">Building…</span>
          <span v-else-if="!providers.list && !providers.error" role="status" class="text-surface-muted">Checking…</span>
        </div>
        <div v-if="buildErrors.length" role="alert" class="flex flex-col items-start gap-2">
          <p class="text-danger">The build failed.</p>
          <ul class="max-h-28 overflow-auto font-mono text-[11px]">
            <li v-for="(error, i) in buildErrors.slice(0, 20)" :key="i">{{ error }}</li>
          </ul>
          <Btn :disabled="!!problem" @click="anyway">Preview without a build</Btn>
        </div>
        <p v-if="providers.error" role="alert" class="text-danger">{{ providers.error }}</p>
        <p v-if="failed" role="alert" class="text-danger">{{ failed }}</p>
        <VerifyRun ref="request" place="paper" :sections="sections" :attachments="values" />
      </div>
    </div>
  </Modal>
</template>

<style scoped>
.tab { padding:4px 11px; border-radius:9px; }
.tab[aria-selected=true] { background:var(--sidebar-hover); font-weight:600; }
</style>
