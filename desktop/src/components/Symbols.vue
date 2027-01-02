<script setup lang="ts">
import { computed, onActivated, ref } from "vue";
import { arrowThrough, symbols, symbolGroups } from "../lib/writing";
import { readStored, writeStored } from "../lib/storage";

const emit = defineEmits<{ insert: [command: string] }>();
const field = ref<HTMLInputElement>();
const query = ref("");

const stored = () => readStored("symbol-recent")?.split(" ") ?? [];
// Read when the tab is shown, so the grid never moves under the pointer while inserting.
const recent = ref(stored());
const sections = computed(() => {
  const term = query.value.trim().toLowerCase();
  if (term) {
    const name = query.value.trim().replace(/^\\/, "");
    const matches = symbols.filter(item => item.search.includes(term))
      .sort((a, b) => Number(b.command.slice(1) === name) - Number(a.command.slice(1) === name));
    return matches.length ? [{ name: "", items: matches }] : [];
  }
  const used = recent.value.flatMap(command => symbols.filter(item => item.command === command)).slice(0, 12);
  return [
    ...(used.length ? [{ name: "Recent", items: used }] : []),
    ...symbolGroups.map(name => ({ name, items: symbols.filter(item => item.group === name) })),
  ];
});

/** The one glyph that Tab reaches. Arrows go on from there. */
const active = ref("");
const first = computed(() => sections.value[0] && sections.value[0].name + sections.value[0].items[0].command);
const tabbable = computed(() =>
  sections.value.some(s => s.items.some(item => s.name + item.command === active.value)) ? active.value : first.value);

function choose(command: string) {
  writeStored("symbol-recent", [command, ...stored().filter(other => other !== command)].slice(0, 24).join(" "));
  emit("insert", command);
}

const grid = ref<HTMLElement>();
function enter() {
  grid.value?.querySelector<HTMLElement>("[data-pick]")?.focus();
}
function clear(event: KeyboardEvent) {
  if (!query.value) return;
  event.preventDefault();
  query.value = "";
}
onActivated(() => {
  recent.value = stored();
  field.value?.focus({ preventScroll: true });
});
</script>

<template>
  <div class="search">
    <input ref="field" v-model="query" type="search" placeholder="Search symbols" aria-label="Search symbols"
      @keydown.down.prevent="enter" @keydown.esc="clear" @keydown.enter.prevent="sections.length && choose(sections[0].items[0].command)" />
  </div>
  <div ref="grid" @keydown="arrowThrough($event, field)">
    <section v-for="section in sections" :key="section.name">
      <h3 v-if="section.name" class="group">{{ section.name }}</h3>
      <div class="glyphs">
        <button v-for="item in section.items" :key="item.command" data-pick :title="item.command" :aria-label="item.command"
          :tabindex="section.name + item.command === tabbable ? 0 : -1" @focus="active = section.name + item.command"
          @click="choose(item.command)">{{ item.glyph }}</button>
      </div>
    </section>
  </div>
  <p v-if="!sections.length" class="note">No symbol matches “{{ query.trim() }}”.</p>
</template>

<style scoped>
.glyphs { display:grid; grid-template-columns:repeat(auto-fill, minmax(40px, 1fr)); gap:2px; }
.glyphs button { height:42px; border-radius:10px; font:23px/1 "STIX Two Text", "Times New Roman", serif; }
.glyphs button:is(:hover, :focus-visible) { background:var(--field); }
</style>
