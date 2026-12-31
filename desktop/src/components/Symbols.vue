<script setup lang="ts">
import { computed, onActivated, ref } from "vue";
import { symbols, symbolGroups } from "../lib/writing";
import { readStored, writeStored } from "../lib/storage";
import Icon from "./Icon.vue";

const emit = defineEmits<{ insert: [command: string] }>();
const field = ref<HTMLInputElement>();
const query = ref("");
const group = ref("All");
const favourites = ref(readStored("symbol-favourites")?.split(" ").filter(Boolean) ?? []);
const recent = readStored("symbol-recent")?.split(" ") ?? [];
const active = ref(symbols[0]);
const results = computed(() => {
  const term = query.value.trim().toLowerCase();
  if (term) {
    const name = query.value.trim().replace(/^\\/, "");
    const matches = symbols.filter(item => item.search.includes(term));
    return matches.sort((a, b) => Number(b.command.slice(1) === name) - Number(a.command.slice(1) === name));
  }
  if (group.value === "Recent") return recent.flatMap(cmd => symbols.filter(item => item.command === cmd));
  if (group.value === "Favourites") return symbols.filter(item => favourites.value.includes(item.command));
  return symbols.filter(item => group.value === "All" || item.group === group.value);
});

const highlighted = computed(() => results.value.includes(active.value) ? active.value : results.value[0]);

function favourite(command: string) {
  const list = favourites.value;
  favourites.value = list.includes(command) ? list.filter(cmd => cmd !== command) : [...list, command];
  writeStored("symbol-favourites", favourites.value.join(" "));
}

function choose(command: string) {
  writeStored("symbol-recent", [command, ...recent.filter(cmd => cmd !== command)].slice(0, 24).join(" "));
  emit("insert", command);
}

const grid = ref<HTMLElement>();
function navigate(event: KeyboardEvent, index: number) {
  const moves: Record<string, number> = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -8, ArrowDown: 8 };
  if (!(event.key in moves)) return;
  event.preventDefault();
  grid.value?.querySelectorAll<HTMLButtonElement>(".glyph")[index + moves[event.key]]?.focus();
}
onActivated(() => field.value?.focus());
</script>

<template>
  <div class="flex gap-2">
    <input ref="field" v-model="query" type="search" placeholder="Search symbols or commands" aria-label="Search symbols"
      @keydown.down.prevent="grid?.querySelector('button')?.focus()" @keydown.enter.prevent="results.length && choose(results[0].command)" />
    <select v-model="group" aria-label="Symbol group" @change="query = ''">
      <option v-for="name in ['All', 'Recent', 'Favourites', ...symbolGroups]" :key="name">{{ name }}</option>
    </select>
  </div>
  <div ref="grid" class="my-3 grid h-56 grid-cols-8 content-start gap-1 overflow-auto p-1">
    <div v-for="(item, i) in results" :key="item.command" class="group relative">
      <button :title="item.command" :aria-label="item.command"
        class="glyph h-11 w-full rounded-lg font-serif text-2xl hover:bg-sidebar-hover focus:bg-sidebar-hover"
        @mouseenter="active = item" @focus="active = item" @keydown="navigate($event, i)" @click="choose(item.command)">
        {{ item.glyph }}
      </button>
      <button class="absolute top-0 right-0 grid size-5 place-items-center rounded-full text-accent hover:bg-surface"
        :class="{ 'opacity-0 group-hover:opacity-100 focus:opacity-100': !favourites.includes(item.command) }"
        :aria-label="'Favourite ' + item.command" :aria-pressed="favourites.includes(item.command)"
        @click="favourite(item.command)">
        <Icon name="star" :size="14" :fill="favourites.includes(item.command)" />
      </button>
    </div>
    <p v-if="!results.length" class="col-span-full text-surface-muted">
      {{ query ? "No matching symbols" : group === "Recent" ? "Your last 24 symbols will appear here." : "Use the star to save a symbol." }}
    </p>
  </div>
  <div v-if="results.length" class="flex items-center gap-3 border-t border-surface-border pt-3">
    <code>{{ highlighted.command }}</code>
    <span class="ml-auto text-surface-muted">{{ highlighted.group }}</span>
  </div>
</template>
