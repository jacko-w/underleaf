<script setup lang="ts">
// Markdown export, all on this Mac: tick sections, then export. The preview is there to be asked
// for, and is shown unasked when something needs a look first.
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { figureData, gather, sameDraft, writeExport, type Draft } from "../lib/buildExport";
import { useDraft } from "../lib/drafts";
import { useHost } from "../lib/host";
import { errorMessage } from "../lib/ipc";
import { notify, state } from "../lib/store";
import Btn from "./Btn.vue";
import Panel from "./Panel.vue";
import SectionPicker from "./SectionPicker.vue";

interface Output { name: string; data: Uint8Array; url: string }

const selected = ref(0);
const busy = ref(false);
const draft = shallowRef<Draft>();
const outputs = shallowRef<Output[]>([]);
const problems = ref<string[]>([]);
const tree = ref<InstanceType<typeof SectionPicker>>();
/** The preview is made again if another tool had the side. */
const previewing = useDraft("export:preview", () => false);
const lines = computed(() => draft.value?.markdown.trimEnd().split("\n") ?? []);
const root = state.info?.root;

const host = useHost();

function release(rendered = outputs.value) {
  for (const output of rendered) URL.revokeObjectURL(output.url);
}
onBeforeUnmount(() => release());

async function render(next: Draft) {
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
  return { rendered, failed };
}

async function show(next: Draft) {
  const { rendered, failed } = await render(next);
  release();
  outputs.value = rendered;
  problems.value = [...next.problems, ...failed];
  draft.value = next;
  previewing.value = true;
}

function back() {
  draft.value = undefined;
  previewing.value = false;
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
  const seen = draft.value;
  const shown = seen ?? await gather();
  // Nothing is written past a problem that hasn't been seen.
  if (!seen && (shown.withheld || shown.problems.length)) return show(shown);
  const folder = await open({ directory: true, title: "Choose a folder for the export" });
  if (typeof folder !== "string" || state.info?.root !== root) return;
  const latest = await gather();
  if (!sameDraft(shown, latest)) {
    await show(latest);
    notify("The project changed. Check the new preview, then export.");
    return;
  }
  let figures = outputs.value;
  if (!seen) {
    const { rendered, failed } = await render(latest);
    release(rendered);
    if (failed.length) return show(latest);
    figures = rendered;
  }
  await writeExport(folder, latest.markdown, figures);
  notify(`Exported manuscript.md and ${figures.length} figure${figures.length === 1 ? "" : "s"}`, "success");
  previewing.value = false;
  host.close();
});

onMounted(() => { if (previewing.value) void preview(); });
</script>

<template>
  <Panel title="Export to Markdown" width="40rem" :back="draft ? 'Sections' : undefined" :reading="!!draft" @back="back">
    <div class="text-[13px]">
      <template v-if="!draft">
        <div class="flex items-center">
          <h3 class="group-label flex-1">Sections to export</h3>
          <button class="all" @click="tree?.toggleAll()">{{ tree?.all ? "Clear" : "Select all" }}</button>
        </div>
        <SectionPicker ref="tree" use="export" tree class="px-1" @change="selected = $event" />
      </template>

      <template v-else>
        <p v-if="draft.withheld" role="alert" class="mx-1 mb-3 text-danger">
          {{ draft.withheld }} selected section{{ draft.withheld === 1 ? " is" : "s are" }} missing or incomplete. Go back and check the selection.
        </p>
        <template v-if="problems.length">
          <h3 class="group-label">Check before exporting</h3>
          <ul aria-label="Problems">
            <li v-for="problem in problems" :key="problem" class="tile">{{ problem }}</li>
          </ul>
        </template>
        <div tabindex="0" aria-label="Markdown preview" class="sheet">
          <p v-for="(line, i) in lines" :key="i" :class="/^(#{1,6}) /.test(line) && ['heading', `h${line.indexOf(' ')}`]">{{ line || " " }}</p>
        </div>
        <ul v-if="outputs.length" aria-label="Figures" class="mt-3 grid grid-cols-3 gap-2">
          <li v-for="output in outputs" :key="output.name" class="min-w-0">
            <span class="flex h-24 items-center justify-center rounded-lg bg-white">
              <img :src="output.url" :alt="output.name" class="max-h-full max-w-full" />
            </span>
            <span class="block truncate">{{ output.name }}</span>
            <span v-if="draft.figures.find(f => f.name === output.name)?.referenced" class="block text-surface-muted">Referenced only</span>
          </li>
        </ul>
      </template>
    </div>
    <template #actions>
      <Btn v-if="!draft" :disabled="busy || !selected" @click="preview">Preview</Btn>
      <Btn variant="primary" :disabled="busy || (draft ? !draft.markdown.trim() : !selected)" @click="save">Export…</Btn>
    </template>
  </Panel>
</template>

<style scoped>
.all { flex:none; margin:-4px 0 4px; border-radius:8px; padding:3px 6px; font-size:12.5px; color:var(--muted-ink, var(--surface-muted)); }
.all:hover { color:var(--ink, var(--surface-fg)); }
.sheet {
  padding:22px 24px; border-radius:15px; background:var(--tile); box-shadow:0 0 0 1px var(--tile-edge);
  font-size:14px; line-height:1.65; white-space:pre-wrap; overflow-wrap:anywhere; user-select:text; -webkit-user-select:text;
}
.heading { font-weight:700; }
.h1 { font-size:19px; }
.h2 { font-size:16.5px; }
</style>
