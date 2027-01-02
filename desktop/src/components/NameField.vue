<script setup lang="ts">
// A name typed where it will appear: a new file, a rename, a new project. Return saves and
// Escape cancels. Leaving an untouched field drops it; anything typed waits.
import { onMounted, ref } from "vue";

const props = defineProps<{
  label: string;
  placeholder?: string;
  /** What the field started with. */
  initial?: string;
  /** Selects the name without its extension. */
  selectStem?: boolean;
  /** Why a name can't be used, if it can't. */
  check?: (name: string) => string | undefined;
}>();
const model = defineModel<string>({ required: true });
const emit = defineEmits<{ save: [name: string]; cancel: [] }>();

const input = ref<HTMLInputElement>();
const error = ref("");

function focus() {
  const el = input.value;
  if (!el) return;
  el.focus({ preventScroll: true });
  el.scrollIntoView({ block: "nearest" });
}
defineExpose({ focus });

onMounted(() => {
  focus();
  const dot = props.selectStem ? model.value.lastIndexOf(".") : -1;
  input.value?.setSelectionRange(0, dot > 0 ? dot : model.value.length);
});

function save() {
  const name = model.value.trim();
  if (!name) error.value = "Enter a name.";
  else if (/[\\:*?"<>|]/.test(name) || name.startsWith("/") || name.split("/").includes("..")) {
    error.value = "Names can’t contain \\ : * ? \" < > |";
  } else error.value = props.check?.(name) ?? "";
  if (!error.value) emit("save", name);
}

function leave(event: FocusEvent) {
  // Switching to another app blurs the field but leaves it focused: that is not leaving it.
  if (document.activeElement !== event.target && model.value === (props.initial ?? "")) emit("cancel");
}
</script>

<template>
  <div class="min-w-0 flex-1">
    <input ref="input" v-model="model" class="name-input" :aria-label="label" :placeholder="placeholder"
      :aria-invalid="!!error" spellcheck="false" autocomplete="off" autocapitalize="off"
      @input="error = ''" @click.stop @dblclick.stop @blur="leave"
      @keydown.enter.stop.prevent="!$event.isComposing && save()"
      @keydown.esc.stop.prevent="emit('cancel')" />
    <p v-if="error" role="alert" class="name-error">{{ error }}</p>
  </div>
</template>

<style scoped>
.name-input {
  width:100%; min-width:0; height:26px; padding:0 7px; border:1px solid var(--focus); border-radius:7px;
  background:var(--field); color:var(--ink); font:inherit; font-weight:400; outline:none;
}
.name-input:focus-visible { outline:1px solid var(--focus); outline-offset:0; }
.name-error { padding:3px 2px 0; font-size:12px; font-weight:400; line-height:1.35; color:var(--bad); }
</style>
