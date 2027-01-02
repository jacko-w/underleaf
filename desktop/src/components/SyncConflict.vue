<script setup lang="ts">
// One place both sides changed: take either version, or write the text that should stand there.
import { computed, nextTick, ref } from "vue";
import type { Part } from "../lib/documentSync";
import Btn from "./Btn.vue";
import Icon from "./Icon.vue";

const props = defineProps<{ part: Part; label: string; prose?: boolean }>();
const conflict = computed(() => props.part.conflict!);
const sides = [
  { id: "remote", name: "Overleaf", take: "Use Overleaf’s" },
  { id: "local", name: "Yours", take: "Use yours" },
] as const;
const picked = computed(() => sides.find(side => props.part.text === conflict.value[side.id])?.id);
/** Text that is neither version can only have been written here. */
const editing = ref(props.part.text !== null && !picked.value);
const field = ref<HTMLTextAreaElement>();
/** Both versions, to combine. It only counts once it is edited. */
const start = computed(() => props.part.text ?? conflict.value.local + conflict.value.remote);

function take(side: "local" | "remote") {
  props.part.text = conflict.value[side];
  editing.value = false;
}
async function edit() {
  editing.value = true;
  await nextTick();
  grow();
  field.value?.focus();
}
function grow() {
  const el = field.value;
  if (!el) return;
  el.style.height = "auto";
  el.style.height = Math.min(el.scrollHeight + 2, 420) + "px";
}
function type() {
  props.part.text = field.value!.value;
  grow();
}
</script>

<template>
  <section class="conflict" :class="{ prose }" :aria-label="label" data-change>
    <div v-for="side in sides" :key="side.id" class="version" :class="[side.id, { left: part.text !== null && picked !== side.id }]">
      <h3>{{ side.name }}</h3>
      <p>{{ conflict[side.id] || "Nothing here" }}</p>
    </div>
    <textarea v-if="editing" ref="field" :value="start" :aria-label="'Combined text, ' + label" spellcheck="false" rows="3"
      @input="type" @focus="grow" />
    <div class="choices">
      <Btn v-for="side in sides" :key="side.id" :aria-pressed="picked === side.id && !editing" @click="take(side.id)">
        <Icon v-if="picked === side.id && !editing" name="check" :size="16" />{{ side.take }}
      </Btn>
      <Btn :aria-pressed="editing" @click="edit">Edit together</Btn>
    </div>
  </section>
</template>

<style scoped>
.conflict {
  margin:12px 0; padding:6px; border-radius:14px; background:var(--tile); box-shadow:inset 0 0 0 1px var(--tile-edge);
  font:12.5px/1.65 var(--font-mono);
}
.conflict.prose { font:14px/1.6 Inter, -apple-system, system-ui, sans-serif; }
.version { margin-bottom:4px; padding:8px 12px 9px; border-radius:9px; transition:opacity .15s; }
.version.remote { background:color-mix(in srgb, #c23b2e 11%, transparent); }
.version.local { background:color-mix(in srgb, #138654 14%, transparent); }
.version.left { opacity:.7; }
.version h3 { font:600 12px/1.5 Inter, -apple-system, system-ui, sans-serif; }
.remote h3 { color:var(--bad); }
.local h3 { color:var(--action-ink); }
.version p { white-space:pre-wrap; overflow-wrap:anywhere; user-select:text; -webkit-user-select:text; }
textarea { display:block; width:100%; min-height:64px; margin:8px 0 4px; resize:vertical; font:inherit; }
.choices { display:flex; flex-wrap:wrap; justify-content:flex-end; gap:4px; padding-top:2px; }
.choices [aria-pressed=true] { color:var(--ink); background:var(--selected); font-weight:600; }
</style>
