<script setup lang="ts">
import { computed, onActivated, ref, shallowRef, watch } from "vue";
import { useDraft } from "../lib/drafts";
import type { BibEntry } from "../lib/latex";
import { allFiles, projectBibKeys, state } from "../lib/store";
import { arrowThrough, matchesCitation, shortAuthors } from "../lib/writing";
import Btn from "./Btn.vue";

const emit = defineEmits<{ insert: [text: string] }>();
const field = ref<HTMLInputElement>();
const query = ref("");
const keys = useDraft<string[]>("citations", () => []);
const command = useDraft("citation command", () => "cite");

// There from the first render, so the search field can take the focus at once.
const entries = shallowRef<BibEntry[]>(projectBibKeys());
const refresh = () => { entries.value = projectBibKeys(); };
watch([() => state.tree, () => state.indexed], refresh);
const matches = computed(() => entries.value.filter(entry => matchesCitation(entry, query.value)));
/** What is ticked and still in the bibliography. */
const chosen = computed(() => keys.value.filter(key => entries.value.some(entry => entry.key === key)));
const missing = computed(() => {
  if (entries.value.length) return "";
  if (!allFiles(state.tree).some(path => path.endsWith(".bib"))) return "Add a .bib file to the project to cite from it.";
  return state.indexed ? "Add an entry to your .bib file to cite it." : "Reading the bibliography…";
});

function toggle(key: string) {
  keys.value = chosen.value.includes(key) ? chosen.value.filter(other => other !== key) : [...chosen.value, key];
}
function cite(list: string[]) {
  if (!list.length) return;
  emit("insert", `\\${command.value}{${list.join(",")}}`);
  if (state.openKind === "text") keys.value = [];
}
/** One click cites. Once something is ticked, a click ticks too. */
function pick(key: string) {
  if (chosen.value.length) toggle(key);
  else cite([key]);
}
function submit() {
  if (chosen.value.length) cite(chosen.value);
  else if (matches.value.length) cite([matches.value[0].key]);
}
function clear(event: KeyboardEvent) {
  if (!query.value) return;
  event.preventDefault();
  query.value = "";
}
const list = ref<HTMLElement>();
onActivated(() => {
  refresh();
  field.value?.focus({ preventScroll: true });
});
</script>

<template>
  <p v-if="missing" class="note">{{ missing }}</p>
  <div v-else @keydown.meta.enter.stop.prevent="cite(chosen)" @keydown.ctrl.enter.stop.prevent="cite(chosen)">
    <div class="search">
      <input ref="field" v-model="query" type="search" aria-label="Search citations" placeholder="Author, title, year, key"
        @keydown.down.prevent="list?.querySelector<HTMLElement>('[data-pick]')?.focus()" @keydown.esc="clear"
        @keydown.enter.exact.prevent="submit" />
      <select v-model="command" aria-label="Citation command">
        <option v-for="name in ['cite', 'citep', 'citet', 'parencite', 'textcite', 'autocite']" :key="name" :value="name">\{{ name }}</option>
      </select>
    </div>
    <div ref="list" @keydown="arrowThrough($event, field)">
      <div v-for="(entry, i) in matches" :key="entry.key + i" class="item" :class="{ chosen: chosen.includes(entry.key) }">
        <button class="pick" data-pick @click="pick(entry.key)">
          <span class="font-semibold">{{ [shortAuthors(entry.author), entry.year].filter(Boolean).join(", ") || entry.key }}</span>
          <span v-if="entry.info">{{ entry.info }}</span>
          <span class="under"><code>{{ entry.key }}</code></span>
        </button>
        <input type="checkbox" class="tick" :checked="chosen.includes(entry.key)" :aria-label="'Select ' + entry.key"
          title="Select several" @change="toggle(entry.key)" />
      </div>
    </div>
    <p v-if="!matches.length" class="note">No reference matches “{{ query.trim() }}”.</p>
    <div v-if="chosen.length" class="chosen-actions">
      <Btn variant="primary" @click="cite(chosen)">Insert {{ chosen.length }} {{ chosen.length === 1 ? "citation" : "citations" }}</Btn>
    </div>
  </div>
</template>

<style scoped>
.tick { margin:12px 12px 0 -6px; }
/* Stays in reach however long the list is. */
.chosen-actions { position:sticky; bottom:0; display:flex; justify-content:flex-end; margin-top:12px; pointer-events:none; }
.chosen-actions > * { pointer-events:auto; box-shadow:var(--float-shadow); }
</style>
