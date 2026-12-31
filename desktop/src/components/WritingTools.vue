<script setup lang="ts">
import { nextTick, ref, shallowRef, watch } from "vue";
import { editorBridge, notify, state } from "../lib/store";
import { gotoLocation } from "../lib/sync";
import { findTabular } from "../lib/table";
import { inMath, mathSource, onOwnLines, writingTools, type MathStyle, type WritingTool } from "../lib/writing";
import Modal from "./Modal.vue";
import Symbols from "./Symbols.vue";
import EquationBuilder from "./EquationBuilder.vue";
import Citations from "./Citations.vue";
import Figures from "./Figures.vue";
import References from "./References.vue";
import Tables from "./Tables.vue";
import Btn from "./Btn.vue";

defineProps<{ tool: WritingTool }>();
const selection = editorBridge.selection?.();
const doc = editorBridge.getContent?.() ?? "";
const inside = !!selection && inMath(doc.slice(0, selection.position));
const before = selection ? doc.charAt(selection.position - 1) : "";
const after = selection ? doc.charAt(selection.position + selection.text.length) : "";

// A selection that holds a table edits it, so a new one never overwrites it.
const selectedTable = /\\(?:begin|end)\{(?:tabular\*?|tabularx|longtable|array)\}/.exec(selection?.text ?? "");
const range = selection ? findTabular(doc, selection.position + (selectedTable?.index ?? 0)) : null;
const editing = range && {
  ...range,
  source: doc.slice(range.from, range.to),
  indent: /^[ \t]*/.exec(doc.slice(doc.lastIndexOf("\n", range.from - 1) + 1, range.from))![0],
};

// Grid edits survive tab switches; anything that closes the dialog asks first.
const unsaved = ref(false);
const pending = shallowRef<() => void>();
function leave(action: () => void) {
  if (unsaved.value) pending.value = action;
  else action();
}

watch([() => state.openPath, () => state.info], () => state.ui.writingTool = null);

function dismiss() {
  state.ui.writingTool = null;
  nextTick(() => editorBridge.focus?.());
}

function close() {
  leave(dismiss);
}

function put(text: string) {
  const current = editorBridge.selection?.();
  if (current && current.position === selection?.position && current.text === selection.text) {
    editorBridge.replaceSelection?.(text);
  }
  dismiss();
}

function insert(text: string) {
  leave(() => put(text));
}

function insertBlock(block: string) {
  insert(onOwnLines(block, before, after));
}

function goTo(path: string, line: number, column: number) {
  leave(() => {
    dismiss();
    void gotoLocation(path, line, column);
  });
}

function insertTable(block: string) {
  put(onOwnLines(block, before, after));
}

function replaceTable(text: string) {
  const { from, to, source } = editing!;
  if (!editorBridge.applyChanges?.([{ from, to, expected: source, insert: text }])) {
    notify("The table changed. Reopen it to edit.", "error");
  }
  dismiss();
}

function insertMath(tex: string, style: MathStyle = "inline") {
  insert(mathSource(tex, inside ? "bare" : style, after));
}
</script>

<template>
  <Modal title="Insert" :width="tool === 'tables' ? '52rem' : '32rem'" @close="close">
    <div class="writing px-5 pb-5 text-[13px]">
      <div class="mb-4 flex rounded-xl bg-sidebar-hover p-1">
        <button v-for="(label, id) in writingTools" :key="id" class="flex-1 rounded-lg py-1.5 font-medium"
          :aria-pressed="tool === id" :class="{ 'bg-surface shadow-sm': tool === id }"
          @click="state.ui.writingTool = id">{{ label }}</button>
      </div>
      <div v-if="pending" class="mb-4 flex items-center justify-end gap-2" role="alert">
        <span class="mr-auto">Discard your table edits?</span>
        <Btn @click="pending = undefined">Keep editing</Btn>
        <Btn variant="danger" @click="pending()">Discard</Btn>
      </div>
      <KeepAlive>
        <Symbols v-if="tool === 'symbols'" @insert="insertMath" />
        <EquationBuilder v-else-if="tool === 'equations'" :initial="selection?.text ?? ''" :inside @insert="insertMath" />
        <Citations v-else-if="tool === 'citations'" @insert="insert" />
        <Figures v-else-if="tool === 'figures'" :inside @insert="insertBlock" />
        <Tables v-else-if="tool === 'tables'" :editing :inside @insert="insertTable" @replace="replaceTable"
          @back="close" @dirty="unsaved = $event" />
        <References v-else @insert="insert" @go="goTo" />
      </KeepAlive>
    </div>
  </Modal>
</template>

<style scoped>
.writing :deep(input[type=search]), .writing :deep(textarea), .writing :deep(select) {
  background:var(--sidebar-hover); border-radius:10px; padding:9px 12px;
}
.writing :deep(input[type=search]), .writing :deep(textarea) { width:100%; }
.writing :deep(button:focus-visible), .writing :deep(input:focus), .writing :deep(textarea:focus) {
  outline:2px solid var(--action-ink); outline-offset:1px;
}
</style>
