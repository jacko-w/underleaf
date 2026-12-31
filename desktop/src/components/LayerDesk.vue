<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { defaults, loadShortcuts, moveTool, needsOverleaf, panelPosition, pitch, sides, toolIds, tools, workspace, type Side, type Tool } from "../lib/layers";
import { readStored, writeStored } from "../lib/storage";
import { editorBridge, state } from "../lib/store";
import { writingTools, type WritingTool } from "../lib/writing";
import { mountGlass } from "../lib/nativeGlass";
import { isDarkUi, settings } from "../lib/settings";
import { imagePreview } from "../lib/imagePreview";
import LayerShell from "./LayerShell.vue";
import Icon from "./Icon.vue";
import Dropdown from "./Dropdown.vue";
import MenuItem from "./MenuItem.vue";
import WordCount from "./WordCount.vue";
import PdfPane from "./PdfPane.vue";
import ResearchPanel from "./ResearchPanel.vue";
import ReviewPanel from "./ReviewPanel.vue";
import Sidebar from "./Sidebar.vue";

const emit = defineEmits<{ position: [left: number, width: number] }>();
const transparency = matchMedia("(prefers-reduced-transparency: reduce)");
const opaque = ref(transparency.matches);
function updateTransparency() {
  opaque.value = transparency.matches;
}
const nextTheme = computed(() => isDarkUi() ? "light" : "dark");
const themeLabel = computed(() => `Switch to ${nextTheme.value} mode`);
const deskElement = ref<HTMLElement>();
const glass = computed(() => settings.liquidGlass && !opaque.value);
watch([deskElement, glass], ([element, enabled], _, cleanup) => {
  if (element && enabled) cleanup(mountGlass(element));
}, { flush: "post" });

const prefs = ref(loadShortcuts(readStored("layers")));
const bin = ref<HTMLElement>();
let hold: number | undefined;
const size = ref({ width: window.innerWidth, height: window.innerHeight });
const linked = computed(() => !!state.info?.overleafName);
const ui = state.ui;
const order = ref<Tool[]>([]);
const previewLoaded = ref(false);
const present = ref(new Set<Tool>());
const history = ref<{ id: Tool; before: Tool[] }[]>([]);
const priority = computed(() => history.value.at(-1)?.id);
const desk = computed(() => workspace(size.value.width, size.value.height, prefs.value, order.value, linked.value, priority.value));
watch(desk, ({ left, page }) => emit("position", left, page), { immediate: true });

function setOpen(id: Tool, open: boolean) {
  if (id === "words") ui.wordCountOpen = open;
  if (id === "files") ui.sidebarCollapsed = !open;
  if (id === "review") ui.showReview = open;
  if (id === "research") ui.researchOpen = open;
  if (id === "pdf") {
    ui.layout = open ? "split" : "editor";
    if (!open) ui.showLogs = false;
  }
}

function restore() {
  const last = history.value.pop();
  for (const id of last?.before ?? []) setOpen(id, true);
}

function close(id: Tool) {
  if (priority.value === id) restore();
  history.value = history.value.filter(step => step.id !== id);
  for (const step of history.value) step.before = step.before.filter(t => t !== id);
  setOpen(id, false);
}

function toggle(id: Tool) {
  if (id in writingTools) ui.writingTool = id as WritingTool;
  else if (id === "table") ui.writingTool = "tables";
  else if (id === "grammar") ui.grammarOpen = true;
  else if (id === "incognito") ui.incognitoOpen = true;
  else if (order.value.includes(id)) close(id);
  else setOpen(id, true);
}

// The native View menu and existing panels also drive these flags.
watch(() => [!ui.sidebarCollapsed, ui.showReview && linked.value, ui.layout !== "editor", ui.wordCountOpen, ui.researchOpen], flags => {
  const active = (["files", "review", "pdf", "words", "research"] as Tool[]).filter((_, i) => flags[i]);
  for (const id of active) present.value.add(id);
  if (active.includes("pdf")) previewLoaded.value = true;
  const previous = order.value;
  order.value = [...previous.filter(id => active.includes(id)), ...active.filter(id => !previous.includes(id))];
  if (priority.value && !active.includes(priority.value)) restore();
}, { immediate: true });
watch(() => ui.showLogs, show => { if (show) setOpen("pdf", true); });
watch(() => state.highlightVersion, () => setOpen("pdf", true));

function arrange(id: Tool) {
  if (priority.value === id) return restore();
  const before: Tool[] = [];
  history.value.push({ id, before });
  const col = desk.value.columns.find(c => c.ids.includes(id))!;
  for (const other of order.value) {
    if (other === id) continue;
    const panel = desk.value.columns.find(c => c.ids.includes(other))!;
    if (col === panel || panel.outside !== other) {
      before.push(other);
      setOpen(other, false);
    }
  }
}

function clear() {
  window.dispatchEvent(new Event("clear-layers"));
  history.value = [];
  for (const id of order.value) setOpen(id, false);
  editorBridge.focus?.();
}

function save() {
  writeStored("layers", JSON.stringify(prefs.value));
}

function pinned(id: Tool) {
  return sides.some(side => prefs.value[side].includes(id));
}

function choose(id: Tool, value: Side | "hidden") {
  if (value === "hidden") {
    close(id);
    present.value.delete(id);
  }
  prefs.value = moveTool(prefs.value, id, value);
  save();
}

const drag = ref<{
  tool?: Tool; side: Side; startX: number; startY: number; x: number; y: number;
  both: boolean; moving: boolean; held: boolean; removing: boolean; initial: typeof prefs.value;
}>();
function start(e: PointerEvent, side: Side, tool?: Tool) {
  if (e.button !== 0 || drag.value || !e.isPrimary) return;
  (e.currentTarget as HTMLElement).parentElement!.setPointerCapture(e.pointerId);
  drag.value = { tool, side, startX: e.clientX, startY: e.clientY, x: e.clientX, y: e.clientY,
    both: e.shiftKey, moving: false, held: false, removing: false, initial: prefs.value };
  if (tool) hold = window.setTimeout(() => {
    if (drag.value) drag.value.held = true;
  }, 250);
}

function slide(side: Side, dy: number, both: boolean, initial = prefs.value) {
  const { width, height } = size.value;
  const { columns } = workspace(width, height, initial, order.value, linked.value, priority.value);
  const group = columns.filter(c => both || c.side === side);
  const other = columns.find(c => c.side !== side)!;
  const heights = { ...initial.heights };
  const delta = Math.max(...group.map(c => 58 - c.y), Math.min(dy, ...group.map(c => c.end - c.y)));
  for (const c of group) {
    const y = c.y + delta;
    heights[c.side] = (!both && other.ids.length && Math.abs(y - other.y) < 8 ? other.y : y) / height;
  }
  prefs.value = { ...initial, heights };
}

function move(e: PointerEvent) {
  const d = drag.value;
  if (!d || !e.isPrimary) return;
  const dy = e.clientY - d.startY;
  if (!d.moving && Math.hypot(e.clientX - d.startX, dy) < 6) return;
  d.moving = true;
  d.x = e.clientX;
  d.y = e.clientY;
  if (!d.tool) return slide(d.side, dy, d.both, d.initial);
  const rect = bin.value?.getBoundingClientRect();
  d.removing = !!rect && d.x >= rect.left && d.x <= rect.right && d.y >= rect.top && d.y <= rect.bottom;
  if (d.removing) {
    prefs.value = d.initial;
    return;
  }
  const { left, page, columns } = desk.value;
  const col = columns[e.clientX < left + page / 2 ? 0 : 1];
  const row = Math.max(0, Math.round((e.clientY - col.y) / pitch));
  const visible = col.ids.filter(id => id !== d.tool);
  const index = d.initial[col.side].filter(id => id !== d.tool).indexOf(visible[row]);
  prefs.value = moveTool(d.initial, d.tool, col.side, index < 0 ? undefined : index);
}

function finish(cancel = false) {
  const d = drag.value;
  clearTimeout(hold);
  drag.value = undefined;
  if (!d) return;
  if (cancel) prefs.value = d.initial;
  else if (d.tool && d.removing) choose(d.tool, "hidden");
  else if (d.moving) save();
  else if (d.tool && !d.held) toggle(d.tool);
}

function key(e: KeyboardEvent) {
  if (e.key !== "Escape" || e.defaultPrevented || document.querySelector('[aria-modal=true], [role="menu"]')) return;
  if (drag.value) return finish(true);
  if (e.shiftKey) return clear();
  if (document.querySelector('[role="dialog"]')) return;
  const top = order.value.at(-1);
  if (top && !document.querySelector(".cm-tooltip-autocomplete, .cm-search")) close(top);
}
function resize() {
  size.value = { width: window.innerWidth, height: window.innerHeight };
}
onMounted(() => {
  transparency.addEventListener("change", updateTransparency);
  window.addEventListener("resize", resize);
  window.addEventListener("keydown", key);
});
onBeforeUnmount(() => {
  clearTimeout(hold);
  transparency.removeEventListener("change", updateTransparency);
  window.removeEventListener("resize", resize);
  window.removeEventListener("keydown", key);
});

// Keep a dismissed PDF mounted so returning to it preserves the reading position.
const panels = computed(() => desk.value.columns.flatMap(col => col.ids
  .filter(id => present.value.has(id) || (id === "pdf" && previewLoaded.value))
  .map(id => ({ id, ...panelPosition(col, id, size.value.height, id === priority.value) })),
));
const addPoint = computed(() => {
  const col = desk.value.columns[0];
  return { x: col.x, y: col.y + col.ids.length * pitch };
});
const showBin = computed(() => drag.value?.tool && (drag.value.held || drag.value.moving));
</script>

<template>
  <div ref="deskElement" class="desk" :class="{ moving: drag?.moving, glass }"
    @pointermove="move" @pointerup="$event.isPrimary && finish()" @pointercancel="finish(true)" @lostpointercapture="finish(true)">
    <template v-for="col in desk.columns" :key="col.side">
      <button v-if="col.ids.length" class="grip" :style="{ left: col.x+'px', top: col.y-36+'px' }"
        :title="'Move '+col.side+' shortcuts · Shift moves both'"
        @pointerdown="start($event, col.side)"
        @keydown.up.prevent="slide(col.side, -16, $event.shiftKey); save()"
        @keydown.down.prevent="slide(col.side, 16, $event.shiftKey); save()" />
      <button v-for="(id, i) in col.ids" :key="id" class="point"
        :class="{ target: drag?.moving && drag.tool === id, joined: present.has(id) }"
        :style="{ left: col.x+'px', top: col.y+i*pitch+'px' }"
        :title="tools[id].label" :aria-label="tools[id].label" :aria-expanded="order.includes(id)"
        :disabled="(id === 'table' || id in writingTools) && state.openKind !== 'text'"
        @pointerdown="start($event, col.side, id)" @click="!$event.detail && toggle(id)">
        <Icon :name="tools[id].icon" :fill="order.includes(id)" />
      </button>
    </template>
    <div v-if="drag?.moving && drag.tool" class="point ghost" :style="{ left: drag.x+'px', top: drag.y+'px' }">
      <Icon :name="tools[drag.tool].icon" />
    </div>

    <LayerShell v-for="p in panels" :key="p.id" :panel="p" :height="size.height"
      :open="order.includes(p.id)" :data-layer="p.id"
      :style="{ zIndex: 10 + order.indexOf(p.id), visibility: present.has(p.id) ? 'visible' : 'hidden' }"
      @folded="present.delete(p.id)">
      <div v-if="p.id === 'words'" class="counts">
        <header class="flex items-center justify-between px-5 pt-3 font-semibold">
          Word count
          <button title="Close word count" @click="close('words')"><Icon name="close" :size="16" /></button>
        </header>
        <WordCount />
      </div>
      <component v-else :is="p.id === 'files' ? Sidebar : p.id === 'review' ? ReviewPanel : p.id === 'research' ? ResearchPanel : PdfPane"
        compact :class="p.id === 'files' ? 'tree' : p.id === 'review' || p.id === 'research' ? 'review' : 'preview'" @close="close(p.id)">
        <button class="priority" :title="priority === p.id ? 'Restore arrangement' : 'Make room for '+tools[p.id].label"
          :aria-pressed="priority === p.id" @click="arrange(p.id)">
          <Icon :name="priority === p.id ? 'close_fullscreen' : 'open_in_full'" :size="16" />
        </button>
      </component>
    </LayerShell>
    <Dropdown class="add-point"
      :style="{ left: addPoint.x+'px', top: addPoint.y+'px' }" width="13rem">
      <template #trigger="{ toggle: show, open }">
        <button class="point" title="Add shortcut" aria-label="Add shortcut" :aria-expanded="open" @click="show">
          <Icon name="add" />
        </button>
      </template>
      <MenuItem v-for="id in toolIds.filter(t => linked || !needsOverleaf(t))" :key="id"
        :icon="tools[id].icon" :checked="pinned(id)"
        @select="choose(id, pinned(id) ? 'hidden' : 'left')">
        {{ tools[id].label }}
      </MenuItem>
      <div class="my-1 border-t border-surface-border" />
      <MenuItem icon="restart_alt" @select="prefs = defaults(); save()">Reset points</MenuItem>
    </Dropdown>
    <button class="point theme-switch" :title="themeLabel" :aria-label="themeLabel"
      @click="settings.overallTheme = nextTheme">
      <Icon :name="nextTheme === 'light' ? 'light_mode' : 'dark_mode'" :size="19" />
    </button>
    <div class="corner">
      <div v-if="drag?.tool" ref="bin" class="bin" :style="{ visibility: showBin ? 'visible' : 'hidden' }" :class="{ removing: drag?.removing }" title="Remove shortcut">
        <Icon name="delete" />
      </div>
      <button v-if="!imagePreview && !showBin && order.length" title="Clear desk (⇧Esc)" @click="clear">Clear desk</button>
    </div>
  </div>
</template>


<style scoped>
.desk { position:absolute; inset:0; pointer-events:none; color:var(--toolbar-fg); }
.desk button { pointer-events:auto; }
.point, .grip {
  position:absolute; z-index:30; translate:-50% -50%;
  width:42px; display:grid; place-items:center; touch-action:none;
  transition:left .28s ease, top .34s cubic-bezier(.2,1.55,.38,1), scale .26s cubic-bezier(.18,1.6,.34,1);
}
.point { height:42px; background:var(--toolbar); border-radius:50%; cursor:grab; }
.point:not(.joined):hover { scale:1.07; }
.point:not(.joined):active { scale:.88; }
.point.joined { background:transparent; }
@media (prefers-reduced-motion: no-preference) {
  .point[aria-expanded=true] :deep(span) { animation:pop .44s ease-out; }
  .point.joined[aria-expanded=false] :deep(span) { animation:returning .215s ease-in-out; }
}
@keyframes returning {
  0%, 100% { scale:1; }
  40% { scale:.88; }
  78% { scale:1.12; }
}
@keyframes pop {
  0% { scale:1; }
  22% { scale:.82; }
  56% { scale:1.13; }
  100% { scale:1; }
}
.point:hover { color:var(--action-ink); }
.point[aria-expanded=true] { color:var(--action-ink); }
.grip { height:22px; cursor:ns-resize; }
.grip:before { content:""; width:18px; height:4px; background:currentColor; opacity:.75; border-radius:9px; }
.grip:hover:before { opacity:1; }
.target { outline:1px dashed currentColor; opacity:.45; }
.ghost { z-index:50; transition:none; background:var(--surface); color:var(--action-ink); box-shadow:var(--glass-rim); }
.desk.moving * { transition:none; }
/* Opaque neutral controls remain available if the native material is unavailable. */
.point:not(.joined, .ghost), .corner button {
  background:var(--toolbar);
  box-shadow:inset 0 0 0 1px #81868d;
}
.native-glass .desk .point:not(.ghost) {
  background:transparent;
  box-shadow:var(--glass-rim);
}
.native-glass .desk .corner button { background:transparent; color:transparent; box-shadow:var(--glass-rim); }
.native-glass .layer .tree, .native-glass .layer .review, .native-glass .layer .preview { background:transparent; }
.tree :deep(.material-symbols-outlined) { color:inherit !important; }
.priority { display:grid; place-items:center; width:28px; height:28px; border-radius:50%; }
.priority:hover { background:var(--sidebar-hover); }
.priority[aria-pressed=true] { background:var(--sidebar-hover); }
.layer .tree, .layer .review, .layer .preview { width:100%; height:auto; min-height:0; border:none; border-radius:15px; }
.layer .tree, .layer .review { flex:1 1 auto; }
.tree :deep(ul), .tree :deep(section), .tree :deep(.flex-1), .review :deep(.overflow-auto) { flex-basis:auto; }
.tree :deep(section) { height:auto; border:none; }
.tree :deep(.group) { height:35px; border-radius:10px; }
.tree :deep(.group[aria-current]) { font-weight:600; }
.layer .preview { height:100vh; }
.point.theme-switch {
  left:32px; bottom:34px; translate:none; width:40px; height:40px; cursor:pointer; z-index:31;
}
/* A left-hand PDF can put white paper directly behind the switch. */
.native-glass .desk .point.theme-switch {
  background:color-mix(in srgb, var(--surface) 70%, transparent);
  backdrop-filter:blur(5px);
}
.corner { position:absolute; bottom:34px; right:32px; display:flex; gap:7px; z-index:31; }
.corner button { padding:0 12px; height:40px; color:var(--toolbar-fg); border-radius:24px; font-size:13px;
  box-shadow:0 2px 10px #10162226, 0 0 0 1px #10162218; }
.add-point { position:absolute; z-index:40; }
.add-point .point { cursor:pointer; }
.counts { overflow:auto; }
.bin {
  position:absolute; right:0; bottom:0; display:grid; place-items:center; width:56px; height:56px; border-radius:50%;
  color:#923b35; background:#fff4f1; box-shadow:0 2px 14px #10162222;
}
.bin.removing { color:white; background:#a43e35; }
.corner button:hover { background:var(--header-hover); }
@media (prefers-reduced-motion: reduce) {
  .desk .layer, .desk .point, .desk .grip { transition:none; }
}
</style>
