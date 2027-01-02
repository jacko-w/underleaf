<script setup lang="ts">
import { computed, onActivated, ref } from "vue";
import { useDraft } from "../lib/drafts";
import { lineColumn, loadsPackage, type Label, type LabelKind } from "../lib/references";
import { projectReferences, state } from "../lib/store";
import { arrowThrough } from "../lib/writing";

const emit = defineEmits<{ insert: [text: string]; go: [path: string, line: number, column: number] }>();
const kinds: Record<LabelKind, string> = {
  figure: "Figures", table: "Tables", equation: "Equations", section: "Sections", other: "Other",
};
const field = ref<HTMLInputElement>();
const query = ref("");
/** Empty picks `\eqref` for equations and `\ref` for the rest. */
const command = useDraft("reference command", () => "");

const index = computed(() => projectReferences({ sync: false }));
const counts = computed(() => {
  const counts = new Map<string, number>();
  for (const { key } of index.value.labels) counts.set(key, (counts.get(key) ?? 0) + 1);
  return counts;
});
const missing = computed(() => (index.value.checkMissing ? index.value.uses.filter(use => !counts.value.has(use.key)) : [])
  .map(use => ({ ...use, ...lineColumn(state.texts[use.path], use.from) })));

const commands = computed(() => {
  const texts = Object.entries(state.texts).filter(([path]) => path.endsWith(".tex")).map(([, text]) => text);
  return ["ref", "eqref", "pageref",
    ...(loadsPackage(texts, "cleveref") ? ["cref"] : []),
    ...(loadsPackage(texts, "hyperref") ? ["autoref"] : [])];
});

const groups = computed(() => {
  const term = query.value.trim().toLowerCase();
  const matches = index.value.labels.filter(label => [label.key, label.caption, label.path].join(" ").toLowerCase().includes(term));
  return Object.entries(kinds).map(([kind, name]) => ({ name, labels: matches.filter(label => label.kind === kind) }))
    .filter(group => group.labels.length);
});

function refer(label: Label) {
  emit("insert", `\\${command.value || (label.kind === "equation" ? "eqref" : "ref")}{${label.key}}`);
}
function clear(event: KeyboardEvent) {
  if (!query.value) return;
  event.preventDefault();
  query.value = "";
}
const list = ref<HTMLElement>();
onActivated(() => {
  // Takes in what was typed in the open file just now.
  projectReferences();
  field.value?.focus({ preventScroll: true });
});
</script>

<template>
  <p v-if="!index.labels.length" class="note">Add \label{…} to a figure, table or section to refer to it.</p>
  <div v-else class="search">
    <input ref="field" v-model="query" type="search" aria-label="Search references" placeholder="Search labels"
      @keydown.down.prevent="list?.querySelector<HTMLElement>('[data-pick]')?.focus()" @keydown.esc="clear"
      @keydown.enter.prevent="groups.length && refer(groups[0].labels[0])" />
    <select v-model="command" aria-label="Reference command">
      <option value="">Auto</option>
      <option v-for="name in commands" :key="name" :value="name">\{{ name }}</option>
    </select>
  </div>
  <button v-for="use in missing" :key="use.path + use.from" class="note bad block text-left hover:underline"
    title="Go to it" @click="emit('go', use.path, use.line, use.column)">No label “{{ use.key }}” · {{ use.path }}, line {{ use.line }}</button>
  <div ref="list" @keydown="arrowThrough($event, field)">
    <section v-for="group in groups" :key="group.name">
      <h3 class="group">{{ group.name }}</h3>
      <div v-for="label in group.labels" :key="label.path + label.from" class="item">
        <button class="pick" data-pick @click="refer(label)">
          <span :class="{ context: label.kind === 'equation' }">{{ label.caption || label.key }}</span>
          <span class="under"><code>{{ label.key }}</code> · {{ label.path }}</span>
          <span v-if="counts.get(label.key)! > 1" class="under bad">Used twice. Rename one.</span>
        </button>
      </div>
    </section>
  </div>
  <p v-if="index.labels.length && !groups.length" class="note">No label matches “{{ query.trim() }}”.</p>
</template>

<style scoped>
.item .pick > .context { display:-webkit-box; overflow:hidden; font:12px/1.5 var(--font-mono); -webkit-box-orient:vertical; -webkit-line-clamp:2; }
</style>
