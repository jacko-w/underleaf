<script setup lang="ts">
// Chooses which sections of the whole document a feature may read. Nothing is chosen by default.
import { computed, onMounted, ref, watch } from "vue";
import { visibility, type Outline, type Use } from "../lib/exporting";
import { errorMessage } from "../lib/ipc";
import { checkState, toggle } from "../lib/sections";
import { flushSave, notify } from "../lib/store";
import Btn from "./Btn.vue";

const props = defineProps<{ use: Use }>();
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
      <div class="flex gap-2">
        <Btn :disabled="busy" @click="save(new Set(rows.filter(r => !r.blocked).map(r => r.id)))">Select all</Btn>
        <Btn :disabled="busy" @click="save(new Set())">Clear</Btn>
      </div>
      <p v-for="warning in outline.warnings" :key="warning" class="text-surface-muted">{{ warning }}</p>
      <ul aria-label="Sections" class="min-h-0 overflow-auto">
        <li v-for="(row, i) in rows" :key="row.id">
          <p v-if="row.path !== rows[i - 1]?.path" class="mt-2 font-mono text-[11px] text-surface-muted">{{ row.path }}</p>
          <label class="flex items-center gap-2 py-0.5" :style="{ paddingLeft: `${row.front ? 0 : (row.level - indent) * 16}px` }">
            <input type="checkbox" :disabled="busy || row.blocked" :checked="checkState(rows, i, selected).checked"
              :indeterminate="checkState(rows, i, selected).mixed" @change="tick(i, $event)" />
            <span class="min-w-0 truncate">{{ row.title }}</span>
            <span v-if="row.state === 'changed'" class="shrink-0 text-danger">Outline changed. Select again.</span>
            <span v-else-if="row.blocked" class="shrink-0 text-surface-muted">Uses a macro that starts sections or loads files.</span>
          </label>
        </li>
      </ul>
    </template>
  </div>
</template>
