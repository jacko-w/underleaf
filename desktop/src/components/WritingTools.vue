<script setup lang="ts">
import { nextTick, watch } from "vue";
import { editorBridge, state } from "../lib/store";
import { gotoLocation } from "../lib/sync";
import { inMath, mathSource, onOwnLines, writingTools, type MathStyle, type WritingTool } from "../lib/writing";
import Modal from "./Modal.vue";
import Symbols from "./Symbols.vue";
import EquationBuilder from "./EquationBuilder.vue";
import Citations from "./Citations.vue";
import Figures from "./Figures.vue";
import References from "./References.vue";

defineProps<{ tool: WritingTool }>();
const selection = editorBridge.selection?.();
const doc = editorBridge.getContent?.() ?? "";
const inside = !!selection && inMath(doc.slice(0, selection.position));
const before = selection ? doc.charAt(selection.position - 1) : "";
const after = selection ? doc.charAt(selection.position + selection.text.length) : "";

watch([() => state.openPath, () => state.info], () => state.ui.writingTool = null);

function close() {
  state.ui.writingTool = null;
  nextTick(() => editorBridge.focus?.());
}

function insert(text: string) {
  const current = editorBridge.selection?.();
  if (current && current.position === selection?.position && current.text === selection.text) {
    editorBridge.replaceSelection?.(text);
  }
  close();
}

function insertBlock(block: string) {
  insert(onOwnLines(block, before, after));
}

function goTo(path: string, line: number, column: number) {
  close();
  void gotoLocation(path, line, column);
}

function insertMath(tex: string, style: MathStyle = "inline") {
  insert(mathSource(tex, inside ? "bare" : style, after));
}
</script>

<template>
  <Modal title="Insert" width="32rem" @close="close">
    <div class="writing px-5 pb-5 text-[13px]">
      <div class="mb-4 flex rounded-xl bg-sidebar-hover p-1">
        <button v-for="(label, id) in writingTools" :key="id" class="flex-1 rounded-lg py-1.5 font-medium"
          :aria-pressed="tool === id" :class="{ 'bg-surface shadow-sm': tool === id }"
          @click="state.ui.writingTool = id">{{ label }}</button>
      </div>
      <KeepAlive>
        <Symbols v-if="tool === 'symbols'" @insert="insertMath" />
        <EquationBuilder v-else-if="tool === 'equations'" :initial="selection?.text ?? ''" :inside @insert="insertMath" />
        <Citations v-else-if="tool === 'citations'" @insert="insert" />
        <Figures v-else-if="tool === 'figures'" :inside @insert="insertBlock" />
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
