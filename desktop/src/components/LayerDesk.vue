<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { defaults, loadShortcuts, moveTool, panelPosition, pitch, sides, toolIds, tools, workspace, type Side, type Tool } from "../lib/layers";
import { readStored, writeStored } from "../lib/storage";
import { editorBridge, state, syncToPdf } from "../lib/store";
import { syncFromPdfView } from "../lib/pdfSync";
import { insertTable } from "../lib/menu";
import Icon from "./Icon.vue";
import Modal from "./Modal.vue";
import PdfPane from "./PdfPane.vue";
import ReviewPanel from "./ReviewPanel.vue";
import Sidebar from "./Sidebar.vue";

const emit = defineEmits<{ position: [left: number, width: number]; toolbar: []; clear: [] }>();
const prefs = ref(loadShortcuts(readStored("layers")));
const customise = ref(!readStored("layers"));
const size = ref({ width: window.innerWidth, height: window.innerHeight });
const linked = computed(() => !!state.info?.overleafName);
const ui = state.ui;
const order = ref<Tool[]>([]);
const previewLoaded = ref(false);
const history = ref<{ id: Tool; before: Tool[] }[]>([]);
const priority = computed(() => history.value.at(-1)?.id);
const desk = computed(() => workspace(size.value.width, size.value.height, prefs.value, order.value, linked.value, priority.value));
watch(desk, ({ left, page }) => emit("position", left, page), { immediate: true });

function setOpen(id: Tool, open: boolean) {
  if (id === "files") ui.sidebarCollapsed = !open;
  if (id === "review") ui.showReview = open;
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
  if (id === "words") ui.wordCountOpen = true;
  else if (id === "table") insertTable();
  else if (order.value.includes(id)) close(id);
  else setOpen(id, true);
}

// The native View menu and existing panels also drive these flags.
watch(() => [!ui.sidebarCollapsed, ui.showReview && linked.value, ui.layout !== "editor"], flags => {
  const active = (["files", "review", "pdf"] as Tool[]).filter((_, i) => flags[i]);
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
  emit("clear");
  history.value = [];
  for (const id of order.value) setOpen(id, false);
  editorBridge.focus?.();
}

function save() {
  writeStored("layers", JSON.stringify(prefs.value));
}

function choose(id: Tool, value: Side | "hidden") {
  if (value === "hidden") close(id);
  prefs.value = moveTool(prefs.value, id, value);
}

const drag = ref<{
  tool?: Tool; side: Side; startX: number; startY: number; x: number; y: number;
  both: boolean; moving: boolean; initial: typeof prefs.value;
}>();
function start(e: PointerEvent, side: Side, tool?: Tool) {
  if (e.button !== 0 || drag.value || !e.isPrimary) return;
  (e.currentTarget as HTMLElement).parentElement!.setPointerCapture(e.pointerId);
  drag.value = { tool, side, startX: e.clientX, startY: e.clientY, x: e.clientX, y: e.clientY,
    both: e.shiftKey, moving: false, initial: prefs.value };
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
  const { left, page, columns } = desk.value;
  const col = columns[e.clientX < left + page / 2 ? 0 : 1];
  const row = Math.max(0, Math.round((e.clientY - col.y) / pitch));
  const visible = col.ids.filter(id => id !== d.tool);
  const index = d.initial[col.side].filter(id => id !== d.tool).indexOf(visible[row]);
  prefs.value = moveTool(d.initial, d.tool, col.side, index < 0 ? undefined : index);
}

function finish(cancel = false) {
  const d = drag.value;
  drag.value = undefined;
  if (!d) return;
  if (cancel) prefs.value = d.initial;
  else if (d.moving) save();
  else if (d.tool) toggle(d.tool);
}

function key(e: KeyboardEvent) {
  if (e.key !== "Escape" || e.defaultPrevented || document.querySelector('[role="dialog"], [role="menu"]')) return;
  if (drag.value) return finish(true);
  if (e.shiftKey) return clear();
  const top = order.value.at(-1);
  if (top && !document.querySelector(".cm-tooltip-autocomplete, .cm-search")) close(top);
}
function resize() {
  size.value = { width: window.innerWidth, height: window.innerHeight };
}
onMounted(() => {
  window.addEventListener("resize", resize);
  window.addEventListener("keydown", key);
});
onBeforeUnmount(() => {
  window.removeEventListener("resize", resize);
  window.removeEventListener("keydown", key);
});

// Keep a dismissed PDF mounted so returning to it preserves zoom and scroll.
const panels = computed(() => desk.value.columns.flatMap(col => col.ids
  .filter(id => order.value.includes(id) || (id === "pdf" && previewLoaded.value))
  .map(id => ({ id, ...panelPosition(col, id, size.value.height, id === priority.value) })),
));
</script>

<template>
  <div class="desk" :class="{ moving: drag?.moving }"
    @pointermove="move" @pointerup="$event.isPrimary && finish()" @pointercancel="finish(true)" @lostpointercapture="finish(true)">
    <template v-for="col in desk.columns" :key="col.side">
      <button v-if="col.ids.length" class="grip" :style="{ left: col.x+'px', top: col.y-36+'px' }"
        :title="'Move '+col.side+' shortcuts · Shift moves both'"
        @pointerdown="start($event, col.side)"
        @keydown.up.prevent="slide(col.side, -16, $event.shiftKey); save()"
        @keydown.down.prevent="slide(col.side, 16, $event.shiftKey); save()" />
      <button v-for="(id, i) in col.ids" :key="id" class="point"
        :class="{ target: drag?.moving && drag.tool === id }"
        :style="{ left: col.x+'px', top: col.y+i*pitch+'px' }"
        :title="tools[id].label" :aria-label="tools[id].label" :aria-expanded="order.includes(id)"
        :disabled="id === 'table' && state.openKind !== 'text'"
        @pointerdown="start($event, col.side, id)" @click="!$event.detail && toggle(id)">
        <Icon :name="tools[id].icon" />
      </button>
    </template>
    <div v-if="drag?.moving && drag.tool" class="point ghost" :style="{ left: drag.x+'px', top: drag.y+'px' }">
      <Icon :name="tools[drag.tool].icon" />
    </div>

    <TransitionGroup name="grow">
      <section v-for="p in panels"
        :inert="!order.includes(p.id)" :key="p.id"
        class="layer" :class="{ right: p.right, overlay: !p.outside }" :data-layer="p.id"
        :style="{ left: p.x+'px', top: p.top+'px', width: p.width+'px', zIndex: 10 + order.indexOf(p.id),
          '--join': p.center-p.top+'px', '--limit': size.height-p.top-66+'px' }">
        <div class="panel-head">
          <b>{{ tools[p.id].label }}</b>
          <template v-if="p.id === 'pdf' && state.synctexAvailable && state.pdfData">
            <button title="Show source location in PDF" @click="syncToPdf()"><Icon name="my_location" :size="17" /></button>
            <button title="Show PDF location in source" @click="syncFromPdfView()"><Icon name="code" :size="17" /></button>
          </template>
          <button :title="priority === p.id ? 'Restore arrangement' : 'Make room for '+tools[p.id].label"
            :aria-pressed="priority === p.id" @click="arrange(p.id)">
            <Icon :name="priority === p.id ? 'close_fullscreen' : 'open_in_full'" :size="16" />
          </button>
          <button v-if="p.id === 'pdf'" title="Close PDF" @click="close('pdf')"><Icon name="close" :size="18" /></button>
        </div>
        <Sidebar v-if="p.id === 'files'" class="tree" />
        <ReviewPanel v-else-if="p.id === 'review'" class="review" @close="close('review')" />
        <PdfPane v-else class="preview" />
      </section>
    </TransitionGroup>
    <div class="corner">
      <button v-if="order.length" title="Clear desk (⇧Esc)" @click="clear">Clear desk</button>
      <button title="Customise shortcuts" @click="customise = true"><Icon name="tune" /></button>
      <button title="Project toolbar" @click="emit('toolbar')"><Icon name="more_horiz" /></button>
    </div>
    <Modal v-if="customise" title="Layers" width="25rem" @close="customise = false; save()">
      <div class="space-y-4 p-5">
        <p>Open a tool without moving your writing. Choose <b>Make room</b> to place it alongside the source.</p>
        <p>Drag circles to reorder or change sides. Drag the grip above them to move a group. Hold Shift to move both.</p>
        <label v-for="id in toolIds.filter(t => linked || t !== 'review')" :key="id" class="flex items-center gap-2">
          <Icon :name="tools[id].icon" /> {{ tools[id].label }}
          <select class="ml-auto rounded bg-toolbar p-1" :value="sides.find(side => prefs[side].includes(id)) ?? 'hidden'"
            @change="choose(id, ($event.target as HTMLSelectElement).value as Side | 'hidden')">
            <option value="left">Left</option><option value="right">Right</option><option value="hidden">Hidden</option>
          </select>
        </label>
        <p class="text-sm text-surface-muted">Use the three dots for project tools or to return to the classic layout.</p>
      </div>
      <template #footer>
        <button class="mr-auto" @click="prefs = defaults()">Reset points</button>
        <button class="rounded-full bg-accent px-4 py-1 text-white" @click="customise = false; save()">Done</button>
      </template>
    </Modal>
  </div>
</template>


<style scoped>
.desk { position:absolute; inset:0; pointer-events:none; color:var(--toolbar-fg); }
.desk button, .layer { pointer-events:auto; }
.point, .grip {
  position:absolute; z-index:30; transform:translate(-50%,-50%);
  width:42px; display:grid; place-items:center; touch-action:none;
  transition:left .28s ease, top .2s ease;
}
.point { height:42px; background:var(--toolbar); border-radius:50%; cursor:grab; }
.point:hover, .point[aria-expanded=true] { color:var(--ol-green); }
.grip { height:22px; cursor:ns-resize; }
.grip:before { content:""; width:18px; height:4px; background:currentColor; opacity:.32; border-radius:9px; }
.grip:hover:before { opacity:1; }
.target { outline:1px dashed currentColor; opacity:.45; }
.ghost { z-index:50; transition:none; background:var(--ol-green); color:white; }
.desk.moving * { transition:none; }
.layer {
  position:absolute; display:flex; flex-direction:column; padding:9px;
  background:var(--toolbar); border-radius:22px; max-height:var(--limit);
  min-height:calc(var(--join) + 32px);
  transition:transform .26s cubic-bezier(.2,.78,.3,1.08), left .28s ease, top .22s ease, visibility .26s;
  transform-origin:calc(100% + 30px) var(--join);
}
.layer.right { transform-origin:-30px var(--join); }
.layer.overlay { filter:drop-shadow(0 5px 14px #0002); }
.layer:before {
  content:""; position:absolute; top:calc(var(--join) - 36px); right:-31px;
  height:72px; width:32px;
  background:radial-gradient(circle at top right,transparent 15px,var(--toolbar) 16px) top/100% 51% no-repeat,
    radial-gradient(circle at bottom right,transparent 15px,var(--toolbar) 16px) bottom/100% 51% no-repeat;
}
.layer.right:before { right:auto; left:-31px; transform:scaleX(-1); }
.layer[inert] { visibility:hidden; transform:scale(0); }
.layer.grow-enter-from, .layer.grow-leave-to { transform:scale(0); }
.layer.grow-leave-active { pointer-events:none; }
.panel-head { display:flex; align-items:center; gap:4px; padding:0 2px 6px 8px; }
.panel-head b { flex:1; }
.panel-head button { display:grid; place-items:center; width:28px; height:28px; border-radius:50%; }
.panel-head button:hover, .panel-head button[aria-pressed=true] { background:var(--surface); }
.layer .tree, .layer .review, .layer .preview { width:100%; height:auto; min-height:0; border:none; border-radius:14px; overflow:hidden; }
.layer .tree, .layer .review { flex:1 1 auto; }
.tree :deep(ul), .tree :deep(section), .tree :deep(.flex-1), .review :deep(.overflow-auto) { flex-basis:auto; }
.tree :deep(section) { height:auto; max-height:240px; }
.layer .preview { height:var(--limit); }
.corner { position:absolute; bottom:14px; right:16px; display:flex; gap:7px; z-index:31; }
.corner button { padding:0 12px; height:40px; background:var(--toolbar); border-radius:24px; font-size:13px; }
.corner button:hover { background:var(--header-hover); }
@media (prefers-reduced-motion: reduce) {
  .desk .layer, .desk .point, .desk .grip, .layer.grow-enter-active, .layer.grow-leave-active { transition:none; }
}
</style>
