<script setup lang="ts">
import { computed, nextTick, onActivated, ref } from "vue";
import katex from "katex";
import { useDraft } from "../lib/drafts";
import type { MathStyle } from "../lib/writing";
import Btn from "./Btn.vue";

const props = defineProps<{ initial: string; inside: boolean }>();
const emit = defineEmits<{ insert: [tex: string, style: MathStyle] }>();
const field = ref<HTMLTextAreaElement>();
const formula = useDraft("equation", () => props.initial);
if (!formula.value.trim()) formula.value = props.initial;
const style = useDraft<MathStyle>("equation style", () => "display");
const templates = {
  Fraction: "\\frac{#a}{b}",
  Root: "\\sqrt{#x}",
  Integral: "\\int_{#a}^{b} f(x)\\,dx",
  Sum: "\\sum_{#i=1}^{n} x_i",
  Matrix: "\\begin{pmatrix}#a & b \\\\ c & d\\end{pmatrix}",
  Cases: "\\begin{cases}#x & x \\ge 0 \\\\ -x & x < 0\\end{cases}",
};

function add(template: string) {
  const input = field.value!;
  const start = input.selectionStart;
  // The marker names the first editable character in each template.
  const offset = template.indexOf("#");
  const selected = input.value.slice(start, input.selectionEnd);
  const value = selected || template[offset + 1];
  const text = template.slice(0, offset) + value + template.slice(offset + 2);
  input.setRangeText(text, start, input.selectionEnd, "end");
  formula.value = input.value;
  nextTick(() => {
    input.focus();
    input.setSelectionRange(start + offset, start + offset + value.length);
  });
}

const preview = computed(() => {
  if (!formula.value.trim()) return "";
  try {
    return katex.renderToString(formula.value, {
      output: "mathml", displayMode: style.value !== "inline", trust: false, maxSize: 20,
    });
  } catch {
    return "";
  }
});

function submit() {
  if (!formula.value.trim()) return;
  emit("insert", formula.value.trim(), style.value);
}
onActivated(() => field.value?.focus());
</script>

<template>
  <div class="mb-3 flex flex-wrap gap-1">
    <button v-for="(template, name) in templates" :key="name" class="rounded-lg px-2 py-1 hover:bg-sidebar-hover"
      :title="template.replace('#', '')" @click="add(template)">{{ name }}</button>
  </div>
  <textarea ref="field" v-model="formula" rows="4" spellcheck="false" aria-label="Equation source"
    class="font-mono" placeholder="Enter LaTeX without math delimiters" @keydown.meta.enter.stop.prevent="submit" />
  <div class="my-3 grid min-h-24 place-items-center overflow-auto rounded-xl border border-surface-border p-3">
    <div v-if="preview" class="text-xl" v-html="preview" />
    <span v-else class="text-surface-muted">{{ formula.trim() ? "Preview unavailable. Check the LaTeX or use a project macro." : "Equation preview" }}</span>
  </div>
  <p v-if="/\\begin\{(pmatrix|cases)\}/.test(formula)" class="mb-3 text-surface-muted">Requires amsmath in your preamble.</p>
  <div class="flex items-center justify-between">
    <span v-if="inside">Inside existing maths</span>
    <select v-else v-model="style" aria-label="Equation style">
      <option value="inline">Inline</option>
      <option value="display">Display</option>
      <option value="numbered">Numbered</option>
    </select>
    <Btn variant="primary" :disabled="!formula.trim()" @click="submit">Insert equation</Btn>
  </div>
</template>
