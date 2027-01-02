<script setup lang="ts">
// Chooses which sections of the whole document a feature may read. Nothing is chosen by default.
import { computed, onMounted, ref, watch } from "vue";
import { visibility, type Outline, type SectionRow, type Use } from "../lib/exporting";
import { errorMessage } from "../lib/ipc";
import { checkState, toggle } from "../lib/sections";
import { flushSave, notify } from "../lib/store";
import Btn from "./Btn.vue";

const props = defineProps<{
  use: Use;
  /** A tree under its files, whose names tick everything in them. Whoever asks for it offers `toggleAll`. */
  tree?: boolean;
}>();
defineSlots<{ meta?(props: { row: SectionRow }): unknown; row?(props: { row: SectionRow }): unknown }>();
const emit = defineEmits<{ change: [selected: number, ids: string[]] }>();

const outline = ref<Outline>();
const busy = ref(true);
const failed = ref("");
const rows = computed(() => outline.value?.sections ?? []);
const selected = computed(() => new Set(rows.value.filter(r => r.state === "visible").map(r => r.id)));
const indent = computed(() => Math.min(...rows.value.filter(r => !r.front).map(r => r.level), 6));
watch(selected, ids => emit("change", ids.size, [...ids]));

async function load() {
  busy.value = true;
  try {
    await flushSave();
    outline.value = await visibility.outline(props.use);
    failed.value = "";
  } catch (error) {
    failed.value = errorMessage(error);
  } finally {
    busy.value = false;
  }
}

async function save(ids: Set<string>) {
  if (!outline.value) return;
  busy.value = true;
  try {
    await flushSave();
    await visibility.set(props.use, [...ids], outline.value.revision);
  } catch (error) {
    notify(errorMessage(error), "error");
  }
  await load();
}

const inFile = (path: string) => rows.value.filter(r => r.path === path && !r.blocked).map(r => r.id);
const whole = (path: string) => inFile(path).length > 0 && inFile(path).every(id => selected.value.has(id));
const partly = (path: string) => !whole(path) && inFile(path).some(id => selected.value.has(id));

function tickFile(path: string, event: Event) {
  const box = event.target as HTMLInputElement;
  const on = !whole(path);
  box.checked = whole(path);
  box.indeterminate = partly(path);
  const next = new Set(selected.value);
  for (const id of inFile(path)) {
    if (on) next.add(id);
    else next.delete(id);
  }
  void save(next);
}

const everything = computed(() => rows.value.filter(r => !r.blocked).map(r => r.id));
const all = computed(() => everything.value.length > 0 && everything.value.every(id => selected.value.has(id)));
const toggleAll = () => save(new Set(all.value ? [] : everything.value));
/** The ticked sections by name, for whoever says what will be shared. */
const chosen = computed(() => rows.value.filter(r => selected.value.has(r.id)).map(r => r.title));
defineExpose({ all, toggleAll, chosen });
/** In a tree, sections sit a step in from their file's name. */
const inset = (row: SectionRow) => (props.tree ? 22 : 0) + (row.front ? 0 : (row.level - indent.value) * 16);

const noted = (row: SectionRow) => row.state === "changed" || row.blocked;

function tick(index: number, event: Event) {
  // Keep showing the saved selection until the new one is stored.
  const box = event.target as HTMLInputElement;
  const saved = checkState(rows.value, index, selected.value);
  box.checked = saved.checked;
  box.indeterminate = saved.mixed;
  void save(toggle(rows.value, index, selected.value));
}

onMounted(load);
</script>

<template>
  <div class="flex min-h-0 flex-col gap-2">
    <p v-if="failed" role="alert" class="text-danger">{{ failed }}</p>
    <p v-else-if="!outline" class="text-surface-muted">Reading the document…</p>
    <template v-else>
      <div v-if="!tree" class="flex gap-2">
        <Btn :disabled="busy" @click="save(new Set(everything))">Select all</Btn>
        <Btn :disabled="busy" @click="save(new Set())">Clear</Btn>
      </div>
      <p v-for="warning in outline.warnings" :key="warning" class="text-surface-muted">{{ warning }}</p>
      <ul aria-label="Sections" class="min-h-0 overflow-auto">
        <li v-for="(row, i) in rows" :key="row.id">
          <template v-if="row.path !== rows[i - 1]?.path">
            <label v-if="tree" class="flex items-center gap-2 py-0.5 font-semibold" :class="{ 'mt-2': i }">
              <input type="checkbox" :disabled="busy || !inFile(row.path).length" :checked="whole(row.path)"
                :indeterminate="partly(row.path)" @change="tickFile(row.path, $event)" />
              <span class="min-w-0 truncate">{{ row.path }}</span>
            </label>
            <p v-else class="mt-2 font-mono text-[11px] text-surface-muted">{{ row.path }}</p>
          </template>
          <!-- A row with something to say about itself wraps; any other is one line. -->
          <label class="flex gap-2 py-0.5" :class="noted(row) ? 'items-start' : 'items-center'"
            :style="{ paddingLeft: `${inset(row)}px` }">
            <input type="checkbox" :class="{ 'mt-0.5': noted(row) }" :disabled="busy || row.blocked"
              :checked="checkState(rows, i, selected).checked" :indeterminate="checkState(rows, i, selected).mixed"
              @change="tick(i, $event)" />
            <span v-if="noted(row)" class="min-w-0 [overflow-wrap:anywhere]">
              {{ row.title }}
              <span v-if="row.state === 'changed'" class="text-danger">Outline changed. Select again.</span>
              <span v-else class="text-surface-muted">Uses a macro that starts sections or loads files.</span>
            </span>
            <span v-else class="min-w-0 truncate" :title="row.title">{{ row.title }}</span>
            <slot name="meta" :row="row" />
          </label>
          <div v-if="$slots.row" :style="{ paddingLeft: `${inset(row) + 22}px` }"><slot name="row" :row="row" /></div>
        </li>
      </ul>
    </template>
  </div>
</template>
