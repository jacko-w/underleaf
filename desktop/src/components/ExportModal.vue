<script setup lang="ts">
import { onBeforeUnmount, ref, shallowRef } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { figureData, gather, sameDraft, writeExport, type Draft } from "../lib/buildExport";
import { errorMessage } from "../lib/ipc";
import { notify, state } from "../lib/store";
import Btn from "./Btn.vue";
import Modal from "./Modal.vue";
import SectionPicker from "./SectionPicker.vue";

interface Output { name: string; data: Uint8Array; url: string }

const selected = ref(0);
const busy = ref(false);
const draft = shallowRef<Draft>();
const outputs = shallowRef<Output[]>([]);
const problems = ref<string[]>([]);
const root = state.info?.root;

function close() {
  state.ui.exportOpen = false;
}

function release() {
  for (const output of outputs.value) URL.revokeObjectURL(output.url);
  outputs.value = [];
}
onBeforeUnmount(release);

async function show(next: Draft) {
  const failed: string[] = [];
  const rendered: Output[] = [];
  for (const figure of next.figures) {
    try {
      const data = await figureData(figure);
      const type = figure.name.endsWith(".png") ? "image/png" : "image/jpeg";
      rendered.push({ name: figure.name, data, url: URL.createObjectURL(new Blob([data as Uint8Array<ArrayBuffer>], { type })) });
    } catch (error) {
      failed.push(`${figure.name} could not be rendered: ${errorMessage(error)}`);
    }
  }
  release();
  outputs.value = rendered;
  problems.value = [...next.problems, ...failed];
  draft.value = next;
}

async function run(task: () => Promise<void>) {
  if (busy.value) return;
  busy.value = true;
  try {
    await task();
  } catch (error) {
    notify(errorMessage(error), "error");
  } finally {
    busy.value = false;
  }
}

const preview = () => run(async () => show(await gather()));

const save = () => run(async () => {
  const folder = await open({ directory: true, title: "Choose a folder for the export" });
  if (typeof folder !== "string" || !draft.value || state.info?.root !== root) return;
  const latest = await gather();
  if (!sameDraft(draft.value, latest)) {
    await show(latest);
    notify("The project changed. Check the new preview, then export.");
    return;
  }
  await writeExport(folder, latest.markdown, outputs.value);
  notify(`Exported manuscript.md and ${outputs.value.length} figure${outputs.value.length === 1 ? "" : "s"}`, "success");
  close();
});
</script>

<template>
  <Modal title="Export to Markdown" width="40rem" layer own-scroll :back="!!draft" @back="draft = undefined" @close="close">
    <div class="flex min-h-0 flex-col gap-3 px-5 pb-3 text-[13px]">
      <template v-if="!draft">
        <p class="text-surface-muted">Only the sections you tick are exported.</p>
        <SectionPicker use="export" @change="selected = $event" />
      </template>
      <div v-else class="min-h-0 overflow-auto">
        <p v-if="draft.withheld" role="alert" class="mb-2 text-danger">
          {{ draft.withheld }} selected section{{ draft.withheld === 1 ? " is" : "s are" }} missing or incomplete. Go back and check the selection.
        </p>
        <pre tabindex="0" aria-label="Markdown preview" class="max-h-64 overflow-auto rounded-xl bg-sidebar-hover p-3 font-mono text-[12px] whitespace-pre-wrap">{{ draft.markdown }}</pre>
        <ul v-if="outputs.length" aria-label="Figures" class="mt-3 grid grid-cols-3 gap-2">
          <li v-for="output in outputs" :key="output.name" class="min-w-0">
            <span class="flex h-24 items-center justify-center rounded-lg bg-white">
              <img :src="output.url" :alt="output.name" class="max-h-full max-w-full" />
            </span>
            <span class="block truncate">{{ output.name }}</span>
            <span v-if="draft.figures.find(f => f.name === output.name)?.referenced" class="block text-surface-muted">Referenced only</span>
          </li>
        </ul>
        <template v-if="problems.length">
          <h3 class="mt-3 font-semibold">Check before exporting</h3>
          <ul aria-label="Problems" class="list-disc pl-5">
            <li v-for="problem in problems" :key="problem">{{ problem }}</li>
          </ul>
        </template>
      </div>
    </div>
    <template #footer>
      <Btn v-if="!draft" variant="primary" :disabled="busy || !selected" @click="preview">Preview</Btn>
      <Btn v-else variant="primary" :disabled="busy || !draft.markdown.trim()" @click="save">Choose folder…</Btn>
    </template>
  </Modal>
</template>
