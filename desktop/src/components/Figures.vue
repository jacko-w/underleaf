<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, ref, type ComponentPublicInstance } from "vue";
import { imageUrl } from "../lib/imagePreview";
import { basename, dirname, relativePath } from "../lib/latex";
import { loadsPackage } from "../lib/references";
import { allFiles, projectReferences, state } from "../lib/store";
import { figureProblem, figureSource } from "../lib/writing";
import Btn from "./Btn.vue";

const props = defineProps<{ inside: boolean }>();
const emit = defineEmits<{ insert: [block: string] }>();

const output = basename(state.mainDocument ?? "").replace(/\.tex$/, ".pdf");
const files = allFiles(state.tree).filter(path => /\.(png|jpe?g|pdf)$/i.test(path) && basename(path) !== output);
const query = ref("");
const matches = computed(() => files.filter(path => path.toLowerCase().includes(query.value.trim().toLowerCase())));
const selected = ref("");

const labels = new Set(projectReferences().labels.map(label => label.key));
const needsGraphicx = !loadsPackage(Object.values(state.texts), "graphicx");
const width = ref(80);
const placement = ref("htbp");
const caption = ref("");
const editedLabel = ref<string>();
const suggestion = computed(() => {
  if (!selected.value) return "";
  const stem = basename(selected.value).replace(/\.[^.]+$/, "").toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, "-").replace(/^-|-$/g, "");
  const base = "fig:" + (stem || "figure");
  let label = base;
  for (let n = 2; labels.has(label); n++) label = `${base}-${n}`;
  return label;
});
const label = computed({
  get: () => editedLabel.value ?? suggestion.value,
  set: value => { editedLabel.value = value; },
});
const options = computed(() => ({
  // TeX runs in the main document's folder.
  path: relativePath(dirname(state.mainDocument ?? state.openPath ?? ""), selected.value),
  width: Number(width.value), placement: placement.value, caption: caption.value, label: label.value,
}));
const problem = computed(() => selected.value ? figureProblem(options.value, labels, props.inside) : "Choose a file.");

// Thumbnails load as they scroll into view. An empty string marks a file that can't be shown.
const urls = reactive<Record<string, string>>({});
const requested = new Set<string>();
let closed = false;
async function load(path: string) {
  if (requested.has(path)) return;
  requested.add(path);
  try {
    const url = await imageUrl(path);
    if (closed) URL.revokeObjectURL(url);
    else urls[path] = url;
  } catch {
    urls[path] = "";
  }
}
const observer = new IntersectionObserver(entries => {
  for (const entry of entries) {
    if (!entry.isIntersecting) continue;
    observer.unobserve(entry.target);
    void load((entry.target as HTMLElement).dataset.path!);
  }
});
function observe(el: Element | ComponentPublicInstance | null) {
  if (el instanceof HTMLElement && !requested.has(el.dataset.path!)) observer.observe(el);
}
onBeforeUnmount(() => {
  closed = true;
  observer.disconnect();
  Object.values(urls).forEach(url => url && URL.revokeObjectURL(url));
});
</script>

<template>
  <p v-if="!files.length" class="text-surface-muted">Upload a PNG, JPG or PDF file to insert a figure.</p>
  <div v-else class="max-h-[60vh] overflow-auto p-0.5">
    <input v-model="query" type="search" aria-label="Search figures" placeholder="Search by path" />
    <div class="my-3 grid max-h-52 grid-cols-3 gap-2 overflow-auto p-0.5">
      <button v-for="path in matches" :key="path" :ref="observe" :data-path="path" :title="path" :aria-pressed="selected === path"
        class="min-w-0 rounded-xl p-1 hover:bg-sidebar-hover" :class="{ 'bg-sidebar-hover': selected === path }"
        @click="selected = path">
        <span class="flex h-20 items-center justify-center rounded-lg bg-white text-[#666]">
          <img v-if="urls[path]" :src="urls[path]" alt="" class="max-h-full max-w-full" />
          <span v-else>{{ urls[path] === "" ? "No preview" : "…" }}</span>
        </span>
        <span class="block truncate">{{ path }}</span>
      </button>
    </div>
    <p v-if="!matches.length" class="text-surface-muted">No matching files</p>
    <template v-if="selected">
      <img v-if="urls[selected]" :src="urls[selected]" :alt="selected" class="mx-auto mb-3 max-h-48 max-w-full rounded-lg bg-white" />
      <label class="mb-2 flex items-center gap-3">Width
        <input v-model.number="width" type="range" min="10" max="100" class="flex-1" />{{ width }}%
      </label>
      <label class="mb-2 flex items-center justify-between">Placement
        <select v-model="placement">
          <option value="htbp">Automatic</option>
          <option value="h">Here</option>
          <option value="t">Top</option>
          <option value="b">Bottom</option>
          <option value="p">Own page</option>
        </select>
      </label>
      <textarea v-model="caption" rows="2" aria-label="Caption" placeholder="Caption (LaTeX)" />
      <label class="mt-2 flex items-center gap-3">Label
        <input v-model="label" aria-label="Figure label" class="min-w-0 flex-1 rounded-lg bg-sidebar-hover px-3 py-2" />
      </label>
      <p v-if="!caption.trim()" class="mt-1 text-surface-muted">The label is added only with a caption.</p>
    </template>
    <p v-if="needsGraphicx" class="mt-2 text-surface-muted">Requires graphicx in your preamble.</p>
  </div>
  <div v-if="files.length" class="mt-3 flex items-center justify-between gap-3">
    <span class="text-surface-muted">{{ problem }}</span>
    <Btn variant="primary" :disabled="!!problem" @click="emit('insert', figureSource(options))">Insert figure</Btn>
  </div>
</template>
