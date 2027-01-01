<script setup lang="ts">
// Every Insert tool, as tabs of one view. What they make goes in at the caret as it is then, so
// the text can be edited while one is open.
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch } from "vue";
import { openTool, scene } from "../lib/desk";
import { dropDraft } from "../lib/drafts";
import { useHost } from "../lib/host";
import { toolIds, tools } from "../lib/layers";
import { editorBridge, notify, state } from "../lib/store";
import { gotoLocation } from "../lib/sync";
import { findTabular } from "../lib/table";
import { inMath, mathSource, onOwnLines, type MathStyle } from "../lib/writing";
import Symbols from "./Symbols.vue";
import EquationBuilder from "./EquationBuilder.vue";
import Citations from "./Citations.vue";
import Figures from "./Figures.vue";
import Panel from "./Panel.vue";
import References from "./References.vue";
import Tables from "./Tables.vue";

const host = useHost();
const tabs = toolIds.filter(id => tools[id].view);

interface Editing { from: number; to: number; source: string; indent: string }
/** What is around the caret. */
function look() {
  const selection = editorBridge.selection?.();
  const doc = editorBridge.getContent?.() ?? "";
  if (!selection) return { inside: false, text: "", before: "", after: "", editing: null };
  // A selection that holds a table edits it, so a new one never overwrites it.
  const held = /\\(?:begin|end)\{(?:tabular\*?|tabularx|longtable|array)\}/.exec(selection.text);
  const range = findTabular(doc, selection.position + (held?.index ?? 0));
  const editing: Editing | null = range && {
    ...range,
    source: doc.slice(range.from, range.to),
    indent: /^[ \t]*/.exec(doc.slice(doc.lastIndexOf("\n", range.from - 1) + 1, range.from))![0],
  };
  return {
    inside: inMath(doc.slice(0, selection.position)),
    text: selection.text,
    before: doc.charAt(selection.position - 1),
    after: doc.charAt(selection.position + selection.text.length),
    editing,
  };
}
const caret = shallowRef(look());
// A table keeps its edits until they are used or discarded, so the caret can't swap it meanwhile.
const unsaved = ref(false);
const table = shallowRef(caret.value.editing);
const round = ref(0);
const draft = computed(() => `table:${table.value?.source ?? "new"}`);
function refresh() {
  caret.value = look();
  if (!unsaved.value) table.value = caret.value.editing;
}
let waiting: ReturnType<typeof setTimeout> | undefined;
watch([() => state.openPath, () => host.id, () => state.cursor.line, () => state.cursor.col], () => {
  clearTimeout(waiting);
  waiting = setTimeout(refresh, 80);
});
onBeforeUnmount(() => clearTimeout(waiting));

function startTable() {
  dropDraft(draft.value);
  unsaved.value = false;
  round.value++;
  refresh();
}

/** Back to the text, which a covering panel or a dialog would hide. */
function done() {
  if (host.kind === "dialog" || scene.value.cover) host.close();
  void nextTick(() => editorBridge.focus?.());
}

function insert(text: string) {
  if (!editorBridge.selection?.()) {
    notify("Open a text file and place the caret first.");
    return false;
  }
  editorBridge.replaceSelection?.(text);
  refresh();
  done();
  return true;
}
function insertBlock(block: string) {
  const { before, after } = look();
  return insert(onOwnLines(block, before, after));
}
function insertMath(tex: string, style: MathStyle = "inline") {
  const { inside, after } = look();
  return insert(mathSource(tex, inside ? "bare" : style === "bare" ? "inline" : style, after));
}
function insertEquation(tex: string, style: MathStyle) {
  if (insertMath(tex, style)) dropDraft("equation");
}
function insertTable(block: string) {
  if (insertBlock(block)) startTable();
}

function replaceTable(text: string) {
  const { from, source } = table.value!;
  // It may have moved since it was opened, but it must still be the same table, and the only one.
  const doc = editorBridge.getContent?.() ?? "";
  const at = doc.startsWith(source, from) ? from : doc.indexOf(source);
  const unique = at === from || (at >= 0 && doc.indexOf(source, at + 1) < 0);
  if (!unique || !editorBridge.applyChanges?.([{ from: at, to: at + source.length, expected: source, insert: text }])) {
    notify("The table changed. Discard these edits to read it again.", "error");
    return;
  }
  startTable();
  done();
}

function goTo(path: string, line: number, column: number) {
  if (host.kind === "dialog") host.close();
  void gotoLocation(path, line, column);
}
</script>

<template>
  <Panel title="Insert" :width="host.id === 'table' ? '52rem' : '32rem'">
    <div class="writing">
      <div class="tabs">
        <button v-for="id in tabs" :key="id" class="tab" :aria-pressed="host.id === id" @click="openTool(id)">{{ tools[id].label }}</button>
      </div>
      <KeepAlive>
        <Symbols v-if="host.id === 'symbols'" @insert="insertMath" />
        <EquationBuilder v-else-if="host.id === 'equations'" :initial="caret.text" :inside="caret.inside" @insert="insertEquation" />
        <Citations v-else-if="host.id === 'citations'" @insert="insert" />
        <Figures v-else-if="host.id === 'figures'" :inside="caret.inside" @insert="insertBlock" />
        <Tables v-else-if="host.id === 'table'" :key="draft + round" :name="draft" :editing="table" :inside="caret.inside"
          @insert="insertTable" @replace="replaceTable" @discard="startTable" @back="done" @dirty="unsaved = $event" />
        <References v-else-if="host.id === 'references'" @insert="insert" @go="goTo" />
      </KeepAlive>
    </div>
  </Panel>
</template>

<style scoped>
.tabs { display:flex; flex-wrap:wrap; gap:2px; margin:0 -4px 14px; }
.tab { padding:4px 10px; border-radius:14px; font-size:13px; }
.tab:hover { background:var(--hover); }
.tab[aria-pressed=true] { background:var(--selected); color:var(--focus); font-weight:550; }
.writing :deep(:is(input[type=search], textarea)) { width:100%; }
</style>
