<script setup lang="ts">
import { computed, onActivated, ref } from "vue";
import { projectReferences, state } from "../lib/store";
import { lineColumn, loadsPackage, type Label, type LabelKind } from "../lib/references";
import Btn from "./Btn.vue";

const emit = defineEmits<{ insert: [text: string]; go: [path: string, line: number, column: number] }>();
const filters: Record<LabelKind | "all", string> = {
  all: "All", figure: "Figures", table: "Tables", equation: "Equations", section: "Sections", other: "Other",
};
const field = ref<HTMLInputElement>();
const query = ref("");
const filter = ref<LabelKind | "all">("all");
const selected = ref<Label>();
const chosen = ref("");

const { labels, uses, checkMissing } = projectReferences();
const counts = new Map<string, number>();
for (const { key } of labels) counts.set(key, (counts.get(key) ?? 0) + 1);
const missing = (checkMissing ? uses.filter(use => !counts.has(use.key)) : [])
  .map(use => ({ ...use, ...lineColumn(state.texts[use.path], use.from) }));

const texts = Object.entries(state.texts).filter(([path]) => path.endsWith(".tex")).map(([, text]) => text);
const commands = ["ref", "eqref", "pageref",
  ...(loadsPackage(texts, "cleveref") ? ["cref"] : []),
  ...(loadsPackage(texts, "hyperref") ? ["autoref"] : [])];
const command = computed({
  get: () => chosen.value || (selected.value?.kind === "equation" ? "eqref" : "ref"),
  set: value => { chosen.value = value; },
});

const matches = computed(() => {
  const term = query.value.trim().toLowerCase();
  return labels.filter(label => (filter.value === "all" || label.kind === filter.value) &&
    [label.key, label.caption, label.path].join(" ").toLowerCase().includes(term));
});
onActivated(() => field.value?.focus());
</script>

<template>
  <div v-if="missing.length" class="mb-3 max-h-24 overflow-auto">
    <button v-for="use in missing" :key="use.path + use.from" class="block break-all text-left text-[var(--ol-red)] hover:underline"
      @click="emit('go', use.path, use.line, use.column)">Missing {{ use.key }} · {{ use.path }}, line {{ use.line }}</button>
  </div>
  <p v-if="!labels.length" class="text-surface-muted">Add a \label to this project to refer to it.</p>
  <template v-else>
    <input ref="field" v-model="query" type="search" aria-label="Search references" placeholder="Search by label, caption or file" />
    <div class="mt-3 flex flex-wrap gap-1">
      <button v-for="(name, id) in filters" :key="id" class="rounded-lg px-2 py-1" :aria-pressed="filter === id"
        :class="{ 'bg-sidebar-hover font-semibold': filter === id }" @click="filter = id">{{ name }}</button>
    </div>
    <div class="my-3 max-h-64 overflow-auto">
      <label v-for="label in matches" :key="label.path + label.from" class="flex cursor-pointer gap-3 rounded-xl p-2 hover:bg-sidebar-hover">
        <input v-model="selected" type="radio" name="reference" :value="label" class="mt-1 self-start" />
        <span class="min-w-0 break-words">
          <strong>{{ label.caption || label.key }}</strong>
          <span class="block text-surface-muted">{{ label.kind }} · {{ label.key }} · {{ label.path }}</span>
          <span v-if="counts.get(label.key)! > 1" class="block text-[var(--ol-red)]">Duplicate label</span>
        </span>
      </label>
      <p v-if="!matches.length" class="text-surface-muted">No matching labels</p>
    </div>
    <div class="flex items-center justify-between">
      <select v-model="command" aria-label="Reference command">
        <option v-for="cmd in commands" :key="cmd" :value="cmd">\{{ cmd }}</option>
      </select>
      <Btn variant="primary" :disabled="!selected" @click="emit('insert', '\\' + command + '{' + selected!.key + '}')">Insert reference</Btn>
    </div>
  </template>
</template>
