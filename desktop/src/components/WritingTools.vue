<script setup lang="ts">
// Every Insert tool, as tabs of one view. What they make goes in at the caret as it is then, so
// the text can be edited while one is open.
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch } from "vue";
import { openTool, scene } from "../lib/desk";
import { dropDraft, useDraft } from "../lib/drafts";
import { useHost } from "../lib/host";
import { tools, type Tool } from "../lib/layers";
import { basename } from "../lib/latex";
import { editorBridge, notify, state } from "../lib/store";
import { gotoLocation } from "../lib/sync";
import { findTabular } from "../lib/table";
import { inMath, mathSource, onOwnLines, type MathStyle } from "../lib/writing";
import Citations from "./Citations.vue";
import Dropdown from "./Dropdown.vue";
import EquationBuilder from "./EquationBuilder.vue";
import Figures from "./Figures.vue";
import Icon from "./Icon.vue";
import MenuItem from "./MenuItem.vue";
import Panel from "./Panel.vue";
import References from "./References.vue";
import Symbols from "./Symbols.vue";
import Tables from "./Tables.vue";

const host = useHost();
/** Short enough that all six fit one line in the narrowest panel. */
const names: Partial<Record<Tool, string>> = {
  symbols: "Symbols", equations: "Equation", citations: "Cite", figures: "Figure", references: "Ref", table: "Table",
};
/** The left panel's first row starts beside the window buttons, where six names don't fit. */
const menu = computed(() => host.kind === "panel" && host.side === "left");

interface Editing { path: string; from: number; source: string; indent: string }
/** What is around the caret. */
function look() {
  const selection = editorBridge.selection?.();
  const doc = editorBridge.getContent?.() ?? "";
  if (!selection) return { inside: false, text: "", before: "", after: "", editing: null };
  // A selection that holds a table edits it, so a new one never overwrites it.
  const held = /\\(?:begin|end)\{(?:tabular\*?|tabularx|longtable|array)\}/.exec(selection.text);
  const range = findTabular(doc, selection.position + (held?.index ?? 0));
  const editing: Editing | null = range && {
    path: state.openPath!,
    from: range.from,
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
// A table keeps its edits until they are used or discarded, so the caret can't swap it meanwhile,
// not even by closing the panel.
const unsaved = useDraft("table unsaved", () => false);
const table = useDraft<Editing | null>("table editing", () => null);
const round = ref(0);
const draft = computed(() => `table:${table.value?.source ?? "new"}`);
function refresh() {
  caret.value = look();
  if (!unsaved.value) table.value = caret.value.editing;
}
// Reopened: a table that wasn't in the text yet waits for the caret to be outside one.
if (!table.value) unsaved.value = false;
refresh();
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

/** `stay` keeps the panel and the focus, for inserting one thing after another. */
function insert(text: string, stay = false) {
  if (!editorBridge.selection?.()) {
    notify("Open a text file and place the caret first.");
    return false;
  }
  editorBridge.replaceSelection?.(text);
  refresh();
  if (!(stay && host.kind === "panel")) done();
  return true;
}
function insertBlock(block: string) {
  const { before, after } = look();
  return insert(onOwnLines(block, before, after));
}
function insertMath(tex: string, style: MathStyle, stay = false) {
  const { inside, after } = look();
  return insert(mathSource(tex, inside ? "bare" : style === "bare" ? "inline" : style, after), stay);
}
function insertTable(block: string) {
  if (insertBlock(block)) startTable();
}

function replaceTable(text: string) {
  const { path, from, source } = table.value!;
  if (state.openPath !== path) return notify(`Open ${basename(path)} to update this table.`);
  // It may have moved since it was opened, but it must still be the same table, and the only one.
  const doc = editorBridge.getContent?.() ?? "";
  const at = doc.startsWith(source, from) ? from : doc.indexOf(source);
  const unique = at === from || (at >= 0 && doc.indexOf(source, at + 1) < 0);
  if (!unique || !editorBridge.applyChanges?.([{ from: at, to: at + source.length, expected: source, insert: text }])) {
    notify("The table changed in the text. Discard these edits to read it again.", "error");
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
  <Panel title="Insert" :width="host.id === 'table' ? '44rem' : '28rem'">
    <template #controls>
      <Dropdown v-if="menu" label="Insert" :width="190">
        <template #trigger="{ toggle, open }">
          <button class="insert-pick" aria-haspopup="menu" :aria-expanded="open" @click="toggle">
            {{ names[host.id!] }}<Icon name="expand_more" :size="15" />
          </button>
        </template>
        <MenuItem v-for="(name, id) in names" :key="id" :checked="host.id === id" @select="openTool(id)">{{ name }}</MenuItem>
      </Dropdown>
      <nav v-else class="insert-tabs" aria-label="Insert">
        <button v-for="(name, id) in names" :key="id" :title="tools[id].label" :aria-pressed="host.id === id"
          @click="openTool(id)">{{ name }}</button>
      </nav>
    </template>

    <div class="writing">
      <p v-if="state.openKind !== 'text'" class="note">Open a text file to insert.</p>
      <KeepAlive>
        <Symbols v-if="host.id === 'symbols'" @insert="insertMath($event, 'inline', true)" />
        <EquationBuilder v-else-if="host.id === 'equations'" :initial="caret.text" :inside="caret.inside" @insert="insertMath" />
        <Citations v-else-if="host.id === 'citations'" @insert="insert" />
        <Figures v-else-if="host.id === 'figures'" :inside="caret.inside" @insert="insertBlock" />
        <Tables v-else-if="host.id === 'table'" :key="draft + round" :name="draft" :editing="table" :inside="caret.inside"
          @insert="insertTable" @replace="replaceTable" @discard="startTable" @back="done" @dirty="unsaved = $event" />
        <References v-else-if="host.id === 'references'" @insert="insert" @go="goTo" />
      </KeepAlive>
    </div>
  </Panel>
</template>

<style>
.insert-tabs { display:flex; flex:1; max-width:330px; justify-content:space-between; margin:0 -2px; white-space:nowrap; }
.insert-tabs button { padding:5px; border-radius:10px; color:var(--muted-ink); font-size:12px; font-weight:550; }
.insert-pick { display:flex; height:28px; align-items:center; gap:4px; padding:0 6px 0 10px; border-radius:14px; font-size:13px; font-weight:550; }
.insert-tabs button:hover, .insert-pick:is(:hover, [aria-expanded=true]) { color:var(--ink); background:var(--hover); }
.insert-tabs button[aria-pressed=true] { color:var(--action-ink); background:var(--selected); }
.classic-dialog .writing { --tile:var(--surface); --tile-edge:var(--surface-border); }

.writing .search { display:flex; gap:6px; margin-bottom:12px; }
.writing .search input { flex:1; min-width:0; height:32px; padding-block:4px; border-radius:16px; }
.writing .search select { flex:none; height:32px; min-height:0; padding-block:0; border-radius:16px; font-size:12.5px; }
.writing textarea { display:block; width:100%; resize:vertical; }
.writing select { font-size:13px; }
.writing .group { margin:14px 2px 6px; color:var(--muted-ink); font-size:12px; font-weight:600; }
.writing .note { margin:0 4px 10px; color:var(--muted-ink); font-size:12.5px; }
.writing .bad { color:var(--bad); }
.writing .row { display:flex; align-items:center; gap:10px; margin-top:10px; font-size:13px; }
.writing .row > span:first-child { flex:none; width:44px; color:var(--muted-ink); }
.writing .row :is(input:not([type=range]), select) { flex:1; min-width:0; }
.writing .row input[type=range] { flex:1; min-width:0; }

/* One result that a click inserts. */
.writing .item {
  display:flex; align-items:flex-start; gap:10px; margin:0 2px 8px; border-radius:14px; overflow:hidden;
  background:var(--tile); box-shadow:0 0 0 1px var(--tile-edge);
}
.writing .item:hover { box-shadow:0 0 0 1px var(--panel-edge); }
.writing .item.chosen { box-shadow:0 0 0 2px var(--focus); }
.writing .item .pick { display:block; flex:1; min-width:0; padding:9px 12px; text-align:left; line-height:1.4; }
.writing .item .pick:focus-visible { outline-offset:-2px; border-radius:14px; }
.writing .item .pick > span { display:block; overflow-wrap:anywhere; }
.writing .item .under { margin-top:3px; color:var(--muted-ink); font-size:12px; }
.writing .item .under code { font-size:11.5px; }

.writing details { margin-top:10px; }
.writing summary { width:fit-content; padding:4px 8px; margin-left:-6px; border-radius:12px; color:var(--muted-ink); font-size:13px; cursor:default; list-style:none; }
.writing summary::-webkit-details-marker { display:none; }
.writing summary::after { content:" ›"; }
.writing details[open] summary::after { content:" ⌄"; }
.writing summary:hover { color:var(--ink); background:var(--hover); }

.writing .panel-actions > .problem { margin-right:auto; flex:1; min-width:8rem; color:var(--muted-ink); font-size:12.5px; }
</style>
