<script setup lang="ts">
import { open } from "@tauri-apps/plugin-dialog";
import { computed, nextTick, onActivated, onBeforeUnmount, reactive, ref, toRefs, type ComponentPublicInstance } from "vue";
import { useDraft } from "../lib/drafts";
import { imageUrl } from "../lib/imagePreview";
import { basename, dirname, relativePath } from "../lib/latex";
import { loadsPackage } from "../lib/references";
import { allFiles, findNode, importFiles, projectReferences, state } from "../lib/store";
import { arrowThrough, figureProblem, figureSource } from "../lib/writing";
import Btn from "./Btn.vue";
import Icon from "./Icon.vue";

const props = defineProps<{ inside: boolean }>();
const emit = defineEmits<{ insert: [block: string] }>();

const blank = () => ({ path: "", caption: "", width: 80, placement: "htbp", label: undefined as string | undefined });
const draft = useDraft("figure", blank);
const { caption, width, placement } = toRefs(draft.value);

const files = computed(() => {
  const output = basename(state.mainDocument ?? "").replace(/\.tex$/, ".pdf");
  return allFiles(state.tree).filter(path => /\.(png|jpe?g|pdf)$/i.test(path) && basename(path) !== output);
});
const query = ref("");
const matches = computed(() => files.value.filter(path => path.toLowerCase().includes(query.value.trim().toLowerCase())));
const selected = computed(() => files.value.includes(draft.value.path) ? draft.value.path : "");

const labels = computed(() => new Set(projectReferences({ sync: false }).labels.map(label => label.key)));
const needsGraphicx = computed(() => !loadsPackage(Object.values(state.texts), "graphicx"));
const label = computed({
  get: () => {
    if (draft.value.label !== undefined) return draft.value.label;
    const stem = basename(selected.value).replace(/\.[^.]+$/, "").toLowerCase()
      .replace(/[^\p{L}\p{N}]+/gu, "-").replace(/^-|-$/g, "");
    const base = "fig:" + (stem || "figure");
    let name = base;
    for (let n = 2; labels.value.has(name); n++) name = `${base}-${n}`;
    return selected.value ? name : "";
  },
  set: value => { draft.value.label = value; },
});
const options = computed(() => ({
  // TeX runs in the main document's folder.
  path: relativePath(dirname(state.mainDocument ?? state.openPath ?? ""), selected.value),
  width: Number(width.value), placement: placement.value, caption: caption.value, label: label.value,
}));
const problem = computed(() => selected.value ? figureProblem(options.value, labels.value, props.inside) : "Choose an image.");

function pick(path: string) {
  Object.assign(draft.value, { path, label: undefined });
  // The grid shrinks around it.
  void nextTick(() => grid.value?.querySelector("[aria-pressed=true]")?.scrollIntoView({ block: "nearest" }));
}

function submit() {
  if (problem.value) return;
  emit("insert", figureSource(options.value));
  if (state.openKind === "text") Object.assign(draft.value, blank());
}

/** Copies an image in beside the others, and picks it. */
async function add() {
  const picked = await open({ title: "Add an image to the project", filters: [{ name: "Images", extensions: ["png", "jpg", "jpeg", "pdf"] }] });
  if (typeof picked !== "string") return;
  const root = state.info!.root + "/";
  if (picked.startsWith(root)) return pick(picked.slice(root.length));
  const folder = files.value.length ? dirname(files.value[0]) : ["figures", "images"].find(name => findNode(name)?.isDir) ?? "";
  await importFiles([picked], folder);
  const path = (folder && folder + "/") + basename(picked);
  if (files.value.includes(path)) pick(path);
}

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

const search = ref<HTMLInputElement>();
const grid = ref<HTMLElement>();
onActivated(() => (search.value ?? grid.value?.querySelector<HTMLElement>("[aria-pressed=true], button"))?.focus({ preventScroll: true }));
</script>

<template>
  <div v-if="files.length > 6" class="search">
    <input ref="search" v-model="query" type="search" aria-label="Search figures" placeholder="Search images" />
  </div>
  <div ref="grid" class="thumbs" :class="{ picked: selected }" @keydown="arrowThrough($event, search)">
    <button v-for="path in matches" :key="path" :ref="observe" data-pick :data-path="path" :title="path" :aria-pressed="selected === path"
      @click="pick(path)">
      <span class="picture">
        <img v-if="urls[path]" :src="urls[path]" alt="" />
        <span v-else>{{ urls[path] === "" ? "No preview" : "…" }}</span>
      </span>
      <span class="truncate">{{ basename(path) }}</span>
    </button>
    <button data-pick class="add" @click="add">
      <span class="picture"><Icon name="add" :size="22" /></span>
      <span>Add image…</span>
    </button>
  </div>
  <p v-if="files.length && !matches.length" class="note">No image matches “{{ query.trim() }}”.</p>
  <div @keydown.meta.enter.stop.prevent="submit" @keydown.ctrl.enter.stop.prevent="submit">
    <template v-if="selected">
      <textarea v-model="caption" rows="2" class="mt-3" aria-label="Caption" placeholder="Caption" />
      <label class="row"><span>Label</span><input v-model="label" aria-label="Figure label" spellcheck="false" autocomplete="off" /></label>
      <p v-if="!caption.trim()" class="note mt-1.5">Add a caption to keep the label.</p>
      <label class="row"><span>Width</span><input v-model.number="width" type="range" min="10" max="100" step="5" aria-label="Width" />
        <output class="w-9 text-right tabular-nums">{{ width }}%</output></label>
      <details>
        <summary>More</summary>
        <label class="row"><span>Place</span>
          <select v-model="placement" aria-label="Placement">
            <option value="htbp">Automatic</option>
            <option value="h">Here</option>
            <option value="t">Top of page</option>
            <option value="b">Bottom of page</option>
            <option value="p">Own page</option>
          </select>
        </label>
      </details>
    </template>
    <p v-if="needsGraphicx && files.length" class="note mt-2">Add \usepackage{graphicx} to your preamble.</p>
    <div v-if="files.length" class="panel-actions">
      <span v-if="problem" class="problem">{{ problem }}</span>
      <Btn variant="primary" :disabled="!!problem" @click="submit">Insert figure</Btn>
    </div>
  </div>
</template>

<style scoped>
.thumbs { display:grid; grid-template-columns:repeat(auto-fill, minmax(112px, 1fr)); gap:8px; padding:3px; }
/* Once one is picked its fields come up, and the rest scroll in their own space. */
.thumbs.picked { max-height:min(240px, 30vh); overflow:auto; }
.thumbs button { display:flex; min-width:0; flex-direction:column; gap:3px; padding:4px; border-radius:12px; font-size:12px; text-align:center; }
.thumbs button:hover { background:var(--hover); }
.thumbs button[aria-pressed=true] { background:var(--selected); box-shadow:0 0 0 2px var(--focus); }
.picture { display:flex; height:76px; align-items:center; justify-content:center; overflow:hidden; border-radius:9px; color:#5c6461; background:#fff; }
.picture img { max-width:100%; max-height:100%; }
.add .picture { color:var(--action-ink); background:var(--field); }
</style>
