<script setup lang="ts">
// Links between numbers or figures and results files: a list, and one link at a time as a nested
// step. Underleaf reads the values itself and none is sent to the AI.
import { computed, onMounted, ref, watch } from "vue";
import { research, type Folder } from "../lib/chat";
import { useDraft } from "../lib/drafts";
import { errorMessage } from "../lib/ipc";
import { decide } from "../lib/overlay";
import { allFiles, projectReferences, state } from "../lib/store";
import {
  figureImage, results, saveFirst,
  type Columns, type LinkView, type ResultLink, type Select, type Statistic, type Trial, shown,
} from "../lib/verify";
import Btn from "./Btn.vue";
import Icon from "./Icon.vue";

/** The link being changed: null shows the list and "" is a new one. */
const editing = defineModel<string | null>({ required: true });

const links = ref<LinkView[]>();
const folders = ref<Folder[]>([]);
const files = ref<string[]>([]);
const columns = ref<Columns>();
const trial = ref<Trial>();
const busy = ref(false);
const failed = ref("");

const figures = computed(() => projectReferences({ sync: false }).labels.filter(l => l.kind === "figure"));
const images = computed(() => allFiles(state.tree).filter(path => /\.(png|jpe?g|pdf|eps|svg)$/i.test(path)));

const blank = () => ({
  id: "", name: "", figure: "", image: "", folder: "", path: "", units: "", scale: "1", run: "",
  statistic: "value" as Statistic, column: "", filters: [] as { column: string; value: string }[],
  pointer: "", variable: "", ranges: [] as { dimension: string; size: number; from: number; to: number }[],
});
/** Kept while another tool has the side. */
const form = useDraft("verify:link", blank);
const variables = computed(() => columns.value?.kind === "netcdf" ? columns.value.variables : []);
const folderName = (path: string) => folders.value.find(f => f.path === path)?.name ?? path;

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

/** The files and columns behind the form as it is. */
function read() {
  columns.value = undefined;
  return attempt(async () => {
    const { folder, path } = form.value;
    files.value = await results.files(folder || null);
    if (!path) return;
    const found = await results.columns(folder || null, path);
    if (form.value.path === path && form.value.folder === folder) columns.value = found;
  });
}
function pickFolder() {
  form.value.path = "";
  pickFile();
}
function pickFile() {
  Object.assign(form.value, { column: "", variable: "", pointer: "", filters: [], ranges: [] });
  void read();
}
function pickVariable() {
  form.value.ranges = (variables.value.find(v => v.name === form.value.variable)?.dimensions ?? [])
    .map(([dimension, size]) => ({ dimension, size, from: 0, to: size - 1 }));
}
function pickFigure() {
  const label = figures.value.find(l => l.key === form.value.figure);
  form.value.image = (label && figureImage(label, state.texts, allFiles(state.tree), state.mainDocument)) || "";
}

function fill(link: LinkView) {
  const { select: s } = link;
  form.value = {
    ...blank(), id: link.id, name: link.name, figure: link.figure ?? "", image: link.image ?? "", folder: link.folder ?? "",
    path: link.path, units: link.units, scale: String(link.scale), run: link.run,
    ...s.kind === "table" ? { column: s.column, statistic: s.statistic, filters: s.filters.map(([column, value]) => ({ column, value })) }
      : s.kind === "json" ? { pointer: s.pointer }
      : { variable: s.variable, statistic: s.statistic, ranges: s.ranges.map(([dimension, from, to]) => ({ dimension, from, to, size: to + 1 })) },
  };
}
function edit(link?: LinkView) {
  if (link) fill(link);
  else form.value = blank();
  trial.value = undefined;
  editing.value = link?.id ?? "";
  void read();
}

/** A saved choice stays on show when its list no longer, or does not yet, offer it. */
const kept = (value: string, list: string[]) => value && !list.includes(value) ? [value, ...list] : list;

// A value shown is only good for the form as it was read.
watch(() => JSON.stringify(form.value), () => { trial.value = undefined; });

function select(): Select | null {
  const f = form.value;
  const kind = columns.value?.kind;
  if (kind === "table" && f.column) {
    return { kind, column: f.column, statistic: f.statistic, filters: f.filters.filter(x => x.column).map(x => [x.column, x.value]) };
  }
  if (kind === "json" && f.pointer) return { kind, pointer: f.pointer };
  if (kind === "netcdf" && f.variable) {
    return { kind, variable: f.variable, statistic: f.statistic, ranges: f.ranges.map(r => [r.dimension, r.from, r.to]) };
  }
  return null;
}

const link = computed<ResultLink | null>(() => {
  const chosen = select();
  const f = form.value;
  if (!chosen || !f.name.trim() || !f.path) return null;
  return {
    id: f.id, name: f.name.trim(), figure: f.figure || null, image: f.image || null,
    folder: f.folder || null, path: f.path, select: chosen,
    units: f.units.trim(), scale: Number(f.scale), run: f.run.trim(),
  };
});

const show = () => attempt(async () => {
  if (!link.value) return;
  await saveFirst();
  const asked = JSON.stringify(link.value);
  const value = await results.read(link.value);
  // The form may have changed while it was being read.
  if (JSON.stringify(link.value) === asked) trial.value = value;
});

const refresh = () => attempt(async () => { links.value = await results.links(); });

async function save() {
  if (!link.value || !trial.value) return;
  await attempt(async () => {
    await saveFirst();
    await results.save(link.value!);
    form.value = blank();
    editing.value = null;
    links.value = await results.links();
  });
}

const current = (id: string) => attempt(async () => {
  await results.figureCurrent(id);
  links.value = await results.links();
});

async function remove() {
  const { id, name } = form.value;
  if (!await decide({ title: `Remove ${name}?`, message: "The link is forgotten. Your results file stays.", confirm: "Remove", danger: true })) return;
  await attempt(async () => {
    await results.remove(id);
    editing.value = null;
    links.value = await results.links();
  });
}

const addFolder = () => attempt(async () => { folders.value = await research.addFolder(); });

onMounted(async () => {
  // Back after another tool had the side.
  if (editing.value !== null) void read();
  await refresh();
  try {
    folders.value = await research.folders();
  } catch (error) {
    failed.value = errorMessage(error);
  }
});
watch(editing, value => { if (value === null) void refresh(); });
</script>

<template>
  <div>
    <p v-if="failed" role="alert" class="mb-3 text-danger">{{ failed }}</p>

    <template v-if="editing === null">
      <p v-if="!links && busy" role="status" class="text-surface-muted">Reading results…</p>
      <p v-else-if="links && !links.length" class="mb-3 text-surface-muted">
        Link a figure or number to a value in a CSV, TSV, JSON or NetCDF file.
      </p>
      <ul v-if="links?.length" aria-label="Linked results">
        <li v-for="item in links" :key="item.id" class="tile">
          <button class="block w-full text-left" :aria-label="`Edit ${item.name}`" @click="edit(item)">
            <span class="flex flex-wrap items-baseline gap-x-2">
              <strong class="grow">{{ item.name }}</strong>
              <span v-if="item.value !== null" class="text-[15px] font-semibold tabular-nums">{{ shown(item.value) }} {{ item.units }}</span>
            </span>
            <span class="mt-1 block text-[12px] text-surface-muted">
              {{ item.folder ? `${folderName(item.folder)}/` : "" }}{{ item.path }} · {{ item.selection }}<template v-if="item.calculation"> · {{ item.calculation }}</template>
              <template v-if="item.figure"> · {{ item.figure }}</template><template v-if="item.run"> · {{ item.run }}</template>
            </span>
          </button>
          <p v-if="item.error" role="alert" class="mt-1 text-danger">{{ item.error }}</p>
          <div v-if="item.stale" class="mt-2 flex flex-wrap items-center gap-2">
            <span class="text-danger">Results changed since this figure was linked.</span>
            <Btn @click="current(item.id)">Figure is current</Btn>
          </div>
        </li>
      </ul>
      <button class="add-row ml-1" @click="edit()"><Icon name="add" :size="16" />Add link…</button>
    </template>

    <form v-else :aria-label="editing ? 'Edit link' : 'New link'" class="flex flex-col gap-3" @submit.prevent="save">
      <label class="row"><span>Name <small>Required</small></span>
        <input v-model="form.name" required placeholder="Region, period and quantity" maxlength="200" />
      </label>
      <label class="row">Figure
        <select v-model="form.figure" @change="pickFigure">
          <option value="">None</option>
          <option v-for="key in kept(form.figure, figures.map(l => l.key))" :key="key" :value="key">{{ key }}</option>
        </select>
      </label>
      <label v-if="form.figure" class="row">Figure file
        <select v-model="form.image">
          <option value="">Unknown</option>
          <option v-for="path in kept(form.image, images)" :key="path" :value="path">{{ path }}</option>
        </select>
      </label>
      <label class="row">Folder
        <select v-model="form.folder" @change="pickFolder">
          <option value="">This project</option>
          <option v-for="path in kept(form.folder, folders.filter(f => f.available).map(f => f.path))" :key="path" :value="path">{{ folderName(path) }}</option>
        </select>
      </label>
      <button type="button" class="add-row -mt-2" @click="addFolder"><Icon name="create_new_folder" :size="16" />Add folder…</button>
      <label class="row"><span>Results file <small>Required</small></span>
        <select v-model="form.path" required @change="pickFile">
          <option value="">Choose…</option>
          <option v-for="file in kept(form.path, files)" :key="file" :value="file">{{ file }}</option>
        </select>
      </label>

      <label v-if="!columns" class="row"><span>What to read <small>Required</small></span>
        <select disabled>
          <option>{{ !form.path ? "Choose a results file first" : busy ? "Reading the file…" : "The file could not be read" }}</option>
        </select>
      </label>
      <template v-else-if="columns.kind === 'table'">
        <label class="row"><span>Column <small>Required</small></span>
          <select v-model="form.column" required>
            <option value="">Choose…</option>
            <option v-for="name in kept(form.column, columns.columns)" :key="name" :value="name">{{ name }}</option>
          </select>
        </label>
        <div v-for="(filter, i) in form.filters" :key="i" class="flex items-center gap-2">
          Where
          <select v-model="filter.column" aria-label="Filter column" class="min-w-0 flex-1">
            <option value="">Column…</option>
            <option v-for="name in kept(filter.column, columns.columns)" :key="name" :value="name">{{ name }}</option>
          </select>
          =
          <input v-model="filter.value" aria-label="Filter value" class="min-w-0 flex-1" />
          <button type="button" aria-label="Remove filter" @click="form.filters.splice(i, 1)"><Icon name="close" :size="15" /></button>
        </div>
        <button type="button" class="add-row -mt-2" @click="form.filters.push({ column: '', value: '' })"><Icon name="add" :size="16" />Add row filter</button>
      </template>
      <label v-else-if="columns.kind === 'json'" class="row"><span>JSON pointer <small>Required</small></span>
        <input v-model="form.pointer" required class="font-mono" placeholder="/results/0/mean" />
      </label>
      <template v-else-if="columns.kind === 'netcdf'">
        <label class="row"><span>Variable <small>Required</small></span>
          <select v-model="form.variable" required @change="pickVariable">
            <option value="">Choose…</option>
            <option v-for="variable in variables" :key="variable.name" :value="variable.name">
              {{ variable.name }}{{ variable.units ? ` (${variable.units})` : "" }}
            </option>
          </select>
        </label>
        <div v-for="range in form.ranges" :key="range.dimension" class="flex items-center gap-2">
          <span class="min-w-0 flex-1 truncate">{{ range.dimension }}</span>
          <input v-model.number="range.from" type="number" min="0" :aria-label="`First ${range.dimension}`" class="w-20" />
          to
          <input v-model.number="range.to" type="number" min="0" :aria-label="`Last ${range.dimension}`" class="w-20" />
        </div>
      </template>

      <label v-if="columns && columns.kind !== 'json'" class="row">Statistic
        <select v-model="form.statistic">
          <option value="value">Value</option>
          <option value="mean">{{ columns.kind === "netcdf" ? "Mean (unweighted)" : "Mean" }}</option>
          <option value="min">Minimum</option>
          <option value="max">Maximum</option>
        </select>
      </label>
      <label class="row">Units
        <input v-model="form.units" placeholder="As the paper writes them" />
      </label>
      <label class="row">Multiply by
        <input v-model="form.scale" inputmode="decimal" />
      </label>
      <label class="row">Run
        <input v-model="form.run" placeholder="Which run made the file" />
      </label>

      <div v-if="trial" role="status" class="tile mb-0!">
        <p><strong class="text-[19px] tabular-nums">{{ shown(trial.value) }} {{ form.units }}</strong></p>
        <p class="text-surface-muted">{{ trial.calculation }}</p>
        <p v-for="range in trial.coordinates" :key="range.dimension" class="text-[12px] text-surface-muted">
          {{ range.dimension }}: {{ range.from }} to {{ range.to }}
        </p>
      </div>
      <div class="panel-actions mt-0!">
        <Btn v-if="editing" class="mr-auto -ml-3" :disabled="busy" @click="remove">Remove</Btn>
        <Btn v-if="!trial" variant="primary" :disabled="!link || busy" @click="show">Show value</Btn>
        <Btn v-else type="submit" variant="primary" :disabled="busy">Save link</Btn>
      </div>
    </form>
  </div>
</template>

<style scoped>
.row { display:flex; flex-direction:column; gap:3px; font-size:12px; font-weight:600; color:var(--muted-ink, var(--surface-muted)); }
.row small { font-size:11.5px; font-weight:400; }
.row > :is(input, select) { min-width:0; font-size:13px; font-weight:400; color:var(--ink, var(--surface-fg)); }
</style>
