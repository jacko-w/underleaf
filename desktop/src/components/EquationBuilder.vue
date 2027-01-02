<script setup lang="ts">
import { computed, nextTick, onActivated, ref } from "vue";
import katex from "katex";
import { useDraft } from "../lib/drafts";
import { loadsPackage } from "../lib/references";
import { state } from "../lib/store";
import type { MathStyle } from "../lib/writing";
import Btn from "./Btn.vue";

const props = defineProps<{ initial: string; inside: boolean }>();
const emit = defineEmits<{ insert: [tex: string, style: MathStyle] }>();
const field = ref<HTMLTextAreaElement>();
const formula = useDraft("equation", () => "");
const style = useDraft<MathStyle>("equation style", () => "display");

const math = (tex: string, display = true) =>
  katex.renderToString(tex, { output: "mathml", displayMode: display, trust: false, maxSize: 20 });
// `#` marks the first editable character of a piece.
const pieces = ([
  ["Fraction", "\\frac{#a}{b}", "\\frac{a}{b}"],
  ["Power", "#x^{n}", "x^n"],
  ["Subscript", "#x_{i}", "x_i"],
  ["Root", "\\sqrt{#x}", "\\sqrt{x}"],
  ["Integral", "\\int_{#a}^{b} f(x)\\,dx", "\\int"],
  ["Sum", "\\sum_{#i=1}^{n} x_i", "\\sum"],
  ["Matrix", "\\begin{pmatrix}#a & b \\\\ c & d\\end{pmatrix}", "(\\begin{smallmatrix}a&b\\\\c&d\\end{smallmatrix})"],
  ["Cases", "\\begin{cases}#x & x \\ge 0 \\\\ -x & x < 0\\end{cases}", "\\{\\begin{smallmatrix}x\\\\y\\end{smallmatrix}"],
]).map(([name, template, face]) => ({ name, template, face: math(face, false) }));

function add(template: string) {
  const input = field.value!;
  const start = input.selectionStart;
  const offset = template.indexOf("#");
  const value = input.value.slice(start, input.selectionEnd) || template[offset + 1];
  input.setRangeText(template.slice(0, offset) + value + template.slice(offset + 2), start, input.selectionEnd, "end");
  formula.value = input.value;
  void nextTick(() => {
    input.focus();
    input.setSelectionRange(start + offset, start + offset + value.length);
  });
}

const preview = computed(() => {
  if (!formula.value.trim()) return "";
  try {
    return math(formula.value, style.value !== "inline" && !props.inside);
  } catch {
    return "";
  }
});
const needsAmsmath = computed(() => /\\begin\{([pbBvV]?matrix|cases|align|gather)/.test(formula.value) &&
  !["amsmath", "mathtools"].some(name => loadsPackage(Object.values(state.texts), name)));

function submit() {
  const tex = formula.value.trim();
  if (!tex) return;
  emit("insert", tex, style.value);
  // It is in the text now, if there was a text to put it in.
  if (state.openKind === "text") formula.value = "";
}
onActivated(() => {
  if (!formula.value.trim()) formula.value = props.initial;
  field.value?.focus({ preventScroll: true });
});
</script>

<template>
  <div class="preview" aria-live="polite">
    <div v-if="preview" v-html="preview" />
    <p v-else-if="formula.trim()">No preview. Check the braces, unless it uses your own macro.</p>
    <p v-else>Preview</p>
  </div>
  <textarea ref="field" v-model="formula" rows="4" spellcheck="false" autocomplete="off" aria-label="Equation source"
    class="font-mono" placeholder="LaTeX, without $ signs" @keydown.meta.enter.stop.prevent="submit" @keydown.ctrl.enter.stop.prevent="submit" />
  <div class="pieces">
    <button v-for="piece in pieces" :key="piece.name" :title="piece.name" :aria-label="piece.name"
      @click="add(piece.template)" v-html="piece.face" />
  </div>
  <p v-if="needsAmsmath" class="note">Add \usepackage{amsmath} to your preamble.</p>
  <div class="panel-actions">
    <select v-if="!inside" v-model="style" class="mr-auto" aria-label="Equation style">
      <option value="inline">Inline</option>
      <option value="display">Display</option>
      <option value="numbered">Numbered</option>
    </select>
    <Btn variant="primary" :disabled="!formula.trim()" @click="submit">Insert equation</Btn>
  </div>
</template>

<style scoped>
.preview { display:grid; min-height:108px; margin-bottom:10px; overflow:auto; place-items:safe center; padding:8px 4px; font-size:22px; }
.preview p { color:var(--muted-ink); font-size:12.5px; text-align:center; }
.pieces { display:flex; flex-wrap:wrap; max-width:330px; justify-content:space-between; margin:8px -2px; }
.pieces button { display:grid; width:34px; height:36px; place-items:center; border-radius:10px; font-size:18px; }
.pieces button:hover { background:var(--hover); }
</style>
