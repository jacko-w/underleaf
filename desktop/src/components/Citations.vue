<script setup lang="ts">
import { computed, onActivated, ref } from "vue";
import { projectBibKeys } from "../lib/store";
import { matchesCitation } from "../lib/writing";
import Btn from "./Btn.vue";

const emit = defineEmits<{ insert: [text: string] }>();
const field = ref<HTMLInputElement>();
const query = ref("");
const keys = ref<string[]>([]);
const command = ref("cite");
const entries = projectBibKeys();
const matches = computed(() => entries.filter(entry => matchesCitation(entry, query.value)));
const source = computed(() => "\\" + command.value + "{" + keys.value.join(",") + "}");
onActivated(() => field.value?.focus());
</script>

<template>
  <p v-if="!entries.length" class="text-surface-muted">Add a .bib file to this project to browse citations.</p>
  <template v-else>
    <input ref="field" v-model="query" type="search" aria-label="Search citations" placeholder="Search by author, title, year or key" />
    <div class="my-3 max-h-64 overflow-auto">
      <label v-for="(entry, i) in matches" :key="entry.key + i" class="flex cursor-pointer gap-3 rounded-xl p-2 hover:bg-sidebar-hover">
        <input v-model="keys" type="checkbox" :value="entry.key" class="mt-1 self-start" />
        <span class="min-w-0 break-words">
          <strong>{{ entry.info || entry.key }}</strong>
          <span class="block text-surface-muted">{{ [entry.author, entry.year, entry.key].filter(Boolean).join(" · ") }}</span>
        </span>
      </label>
      <p v-if="!matches.length" class="text-surface-muted">No matching references</p>
    </div>
    <code v-if="keys.length" class="mb-3 block break-all">{{ source }}</code>
    <div class="flex items-center justify-between">
      <select v-model="command" aria-label="Citation command">
        <option v-for="cmd in ['cite', 'citep', 'citet', 'parencite', 'textcite', 'autocite']" :key="cmd" :value="cmd">\{{ cmd }}</option>
      </select>
      <Btn variant="primary" :disabled="!keys.length" @click="emit('insert', source)">Insert citation</Btn>
    </div>
  </template>
</template>
