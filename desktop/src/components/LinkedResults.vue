<script setup lang="ts">
// Links between numbers or figures and results files. Underleaf reads the values itself and none
// is sent to Claude.
import { computed, onMounted, reactive, ref, watch } from "vue";
import { research, type Folder } from "../lib/chat";
import { errorMessage } from "../lib/ipc";
import { allFiles, projectReferences, state } from "../lib/store";
import {
  figureImage, results, saveFirst,
  type Columns, type LinkView, type ResultLink, type Select, type Statistic, type Trial,
} from "../lib/verify";
import Btn from "./Btn.vue";

const links = ref<LinkView[]>();
const folders = ref<Folder[]>([]);
const files = ref<string[]>([]);
const columns = ref<Columns>();
const trial = ref<Trial>();
const adding = ref(false);
const busy = ref(false);
const failed = ref("");

const figures = computed(() => projectReferences({ sync: false }).labels.filter(l => l.kind === "figure"));
const images = computed(() => allFiles(state.tree).filter(path => /\.(png|jpe?g|pdf|eps|svg)$/i.test(path)));

const blank = () => ({
  name: "", figure: "", image: "", folder: "", path: "", units: "", scale: "1", run: "",
  statistic: "value" as Statistic, column: "", filters: [] as { column: string; value: string }[],
  pointer: "", variable: "", ranges: [] as { dimension: string; size: number; from: number; to: number }[],
});
const form = reactive(blank());
const variables = computed(() => columns.value?.kind === "netcdf" ? columns.value.variables : []);

async function attempt(work: () => Promise<void>) {
  busy.value = true;
  failed.value = "";
  try {
    await work();
  } catch (error) {
    failed.value = errorMessage(error);
  } finally {
    busy.value = false;
  }
}

const refresh = () => attempt(async () => { links.value = await results.links(); });

async function listFiles() {
  form.path = "";
  files.value = [];
  await attempt(async () => { files.value = await results.files(form.folder || null); });
}

function start() {
  Object.assign(form, blank());
  columns.value = trial.value = undefined;
  adding.value = true;
  void listFiles();
}

function addFolder() {
  return attempt(async () => { folders.value = await research.addFolder(); });
}

watch(() => form.path, async path => {
  columns.value = undefined;
  form.column = form.variable = form.pointer = "";
  form.filters = [];
  form.ranges = [];
  if (!path) return;
  await attempt(async () => {
    const found = await results.columns(form.folder || null, path);
    if (form.path === path) columns.value = found;
  });
});
watch(() => form.variable, name => {
  form.ranges = (variables.value.find(v => v.name === name)?.dimensions ?? [])
    .map(([dimension, size]) => ({ dimension, size, from: 0, to: size - 1 }));
});
watch(() => form.figure, key => {
  const label = figures.value.find(l => l.key === key);
  form.image = (label && figureImage(label, state.texts, allFiles(state.tree), state.mainDocument)) || "";
});
// A value shown is only good for the form as it was read.
watch(form, () => { trial.value = undefined; });

function select(): Select | null {
  const kind = columns.value?.kind;
  if (kind === "table" && form.column) {
    return {
      kind, column: form.column, statistic: form.statistic,
      filters: form.filters.filter(f => f.column).map(f => [f.column, f.value]),
    };
  }
  if (kind === "json" && form.pointer) return { kind, pointer: form.pointer };
  if (kind === "netcdf" && form.variable) {
    return {
      kind, variable: form.variable, statistic: form.statistic,
      ranges: form.ranges.map(r => [r.dimension, r.from, r.to]),
    };
  }
  return null;
}

const link = computed<ResultLink | null>(() => {
  const chosen = select();
  if (!chosen || !form.name.trim() || !form.path) return null;
  return {
    id: "", name: form.name.trim(), figure: form.figure || null, image: form.image || null,
    folder: form.folder || null, path: form.path, select: chosen,
    units: form.units.trim(), scale: Number(form.scale), run: form.run.trim(),
  };
});

const show = () => attempt(async () => {
  if (!link.value) return;
  await saveFirst();
  const asked = JSON.stringify(link.value);
  const read = await results.read(link.value);
  // The form may have changed while it was being read.
  if (JSON.stringify(link.value) === asked) trial.value = read;
});

async function add() {
  if (!link.value || !trial.value) return;
  await attempt(async () => {
    await saveFirst();
    await results.save(link.value!);
    adding.value = false;
    links.value = await results.links();
  });
}

const current = (id: string) => attempt(async () => {
  await results.figureCurrent(id);
  links.value = await results.links();
});
const remove = (id: string) => attempt(async () => {
  await results.remove(id);
  links.value = await results.links();
});

onMounted(async () => {
  await refresh();
  try {
    folders.value = await research.folders();
  } catch (error) {
    failed.value = errorMessage(error);
  }
});
</script>

<template>
  <div class="flex flex-col gap-3">
    <p v-if="failed" role="alert" class="text-danger">{{ failed }}</p>
    <p v-if="!links && busy" role="status" class="text-surface-muted">Reading results…</p>
    <p v-else-if="links && !links.length" class="text-surface-muted">
      No linked results yet. Link a figure or number to a value in a CSV, TSV, JSON or NetCDF file.
    </p>
    <ul v-if="links?.length" aria-label="Linked results" class="flex flex-col gap-2">
      <li v-for="item in links" :key="item.id" class="rounded-xl bg-sidebar-hover p-2.5 [overflow-wrap:anywhere]">
        <div class="flex items-center gap-2">
          <strong class="min-w-0 flex-1 truncate">{{ item.name }}</strong>
          <span v-if="item.value !== null" class="font-mono">{{ item.value }} {{ item.units }}</span>
          <button class="underline" :aria-label="`Remove ${item.name}`" @click="remove(item.id)">Remove</button>
        </div>
        <p class="text-[12px] text-surface-muted">
          {{ item.path }} · {{ item.selection }}<template v-if="item.calculation"> · {{ item.calculation }}</template>
          <template v-if="item.figure"> · {{ item.figure }}</template><template v-if="item.run"> · {{ item.run }}</template>
        </p>
        <p v-if="item.error" role="alert" class="text-danger">{{ item.error }}</p>
        <div v-if="item.stale" class="mt-1 flex items-center gap-2">
          <span class="text-danger">Results changed since this figure was linked.</span>
          <Btn @click="current(item.id)">Figure is current</Btn>
        </div>
      </li>
    </ul>
    <div v-if="!adding"><Btn @click="start">Add link…</Btn></div>

    <form v-else aria-label="New link" class="flex flex-col gap-2" @submit.prevent="add">
      <label class="row">Name
        <input v-model="form.name" class="field" placeholder="Region, period and quantity" maxlength="200" />
      </label>
      <label class="row">Figure
        <select v-model="form.figure" class="field">
          <option value="">None</option>
          <option v-for="label in figures" :key="label.key" :value="label.key">{{ label.key }}</option>
        </select>
      </label>
      <label v-if="form.figure" class="row">Figure file
        <select v-model="form.image" class="field">
          <option value="">Unknown</option>
          <option v-for="path in images" :key="path" :value="path">{{ path }}</option>
        </select>
      </label>
      <label class="row">Folder
        <select v-model="form.folder" class="field" @change="listFiles">
          <option value="">This project</option>
          <option v-for="folder in folders.filter(f => f.available)" :key="folder.id" :value="folder.path">{{ folder.name }}</option>
        </select>
      </label>
      <div><Btn @click="addFolder">Add folder…</Btn></div>
      <label class="row">Results file
        <select v-model="form.path" class="field">
          <option value="">Choose…</option>
          <option v-for="file in files" :key="file" :value="file">{{ file }}</option>
        </select>
      </label>

      <template v-if="columns?.kind === 'table'">
        <label class="row">Column
          <select v-model="form.column" class="field">
            <option value="">Choose…</option>
            <option v-for="name in columns.columns" :key="name" :value="name">{{ name }}</option>
          </select>
        </label>
        <div v-for="(filter, i) in form.filters" :key="i" class="flex items-center gap-2">
          Where
          <select v-model="filter.column" aria-label="Filter column" class="field min-w-0 flex-1">
            <option v-for="name in columns.columns" :key="name" :value="name">{{ name }}</option>
          </select>
          =
          <input v-model="filter.value" aria-label="Filter value" class="field min-w-0 flex-1" />
          <button type="button" class="underline" @click="form.filters.splice(i, 1)">Remove</button>
        </div>
        <div><Btn @click="form.filters.push({ column: '', value: '' })">Add row filter</Btn></div>
      </template>
      <label v-else-if="columns?.kind === 'json'" class="row">JSON pointer
        <input v-model="form.pointer" class="field font-mono" placeholder="/results/0/mean" />
      </label>
      <template v-else-if="columns?.kind === 'netcdf'">
        <label class="row">Variable
          <select v-model="form.variable" class="field">
            <option value="">Choose…</option>
            <option v-for="variable in variables" :key="variable.name" :value="variable.name">
              {{ variable.name }}{{ variable.units ? ` (${variable.units})` : "" }}
            </option>
          </select>
        </label>
        <div v-for="range in form.ranges" :key="range.dimension" class="flex items-center gap-2">
          <span class="w-28 shrink-0 truncate">{{ range.dimension }} (0–{{ range.size - 1 }})</span>
          <input v-model.number="range.from" type="number" min="0" :max="range.size - 1" :aria-label="`First ${range.dimension}`" class="field w-24" />
          to
          <input v-model.number="range.to" type="number" min="0" :max="range.size - 1" :aria-label="`Last ${range.dimension}`" class="field w-24" />
        </div>
      </template>

      <label v-if="columns && columns.kind !== 'json'" class="row">Statistic
        <select v-model="form.statistic" class="field">
          <option value="value">Value</option>
          <option value="mean">{{ columns.kind === "netcdf" ? "Mean (unweighted)" : "Mean" }}</option>
          <option value="min">Minimum</option>
          <option value="max">Maximum</option>
        </select>
      </label>
      <label class="row">Units
        <input v-model="form.units" class="field" placeholder="As the manuscript writes them, such as K or %" />
      </label>
      <label class="row">Multiply by
        <input v-model="form.scale" inputmode="decimal" class="field" />
      </label>
      <label class="row">Run
        <input v-model="form.run" class="field" placeholder="Which analysis run made the file" />
      </label>

      <div v-if="trial" role="status" class="rounded-xl bg-sidebar-hover p-2.5">
        <p><strong>{{ trial.value }} {{ form.units }}</strong> · {{ trial.calculation }}</p>
        <p v-for="range in trial.coordinates" :key="range.dimension" class="text-[12px] text-surface-muted">
          {{ range.dimension }}: {{ range.from }} to {{ range.to }}
        </p>
      </div>
      <div class="flex gap-2">
        <Btn :disabled="!link || busy" @click="show">Show value</Btn>
        <Btn type="submit" variant="primary" :disabled="!trial || busy">Save link</Btn>
        <Btn @click="adding = false">Cancel</Btn>
      </div>
    </form>
  </div>
</template>

<style scoped>
.row { display:flex; align-items:center; gap:8px; }
.row > .field { flex:1; min-width:0; }
.row { white-space:nowrap; }
.field { border:1px solid var(--surface-border); border-radius:8px; background:var(--surface); color:var(--surface-fg); padding:4px 8px; }
</style>
