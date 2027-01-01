<script setup lang="ts">
// The tools around the page: two rails of shortcuts, a panel on each side, the theme switch and
// Clear desk. What is open is in lib/desk.ts and where it goes in lib/layers.ts.
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import {
  available, clearDesk, closeTool, desk, frame, isOpen, resetPrefs, resizeDesk, savePrefs, setBadge, setPlace, showSource, toggleTool,
} from "../lib/desk";
import {
  defaults, moveTool, panelBox, pitch, rail, sides, toolIds, tools, type Side, type Tool,
} from "../lib/layers";
import { useMotion } from "../lib/motion";
import { mountGlass } from "../lib/nativeGlass";
import { onEscape, popover } from "../lib/overlay";
import { groups } from "../lib/reviews";
import { isDarkUi, settings } from "../lib/settings";
import { state } from "../lib/store";
import { windowControls } from "../lib/windowControls";
import Dropdown from "./Dropdown.vue";
import Icon from "./Icon.vue";
import LayerShell from "./LayerShell.vue";
import MenuItem from "./MenuItem.vue";
import ToolHost from "./ToolHost.vue";

useMotion();
function resize() {
  resizeDesk(window.innerWidth, window.innerHeight);
}
resize();

const nextTheme = computed(() => isDarkUi() ? "light" : "dark");
const themeLabel = computed(() => `Switch to ${nextTheme.value} mode`);

const transparency = matchMedia("(prefers-reduced-transparency: reduce)");
const opaque = ref(transparency.matches);
function updateTransparency() {
  opaque.value = transparency.matches;
}
const element = ref<HTMLElement>();
watch([element, () => !!state.info && settings.liquidGlass && !opaque.value], ([el, glass], _, cleanup) => {
  if (el && glass) cleanup(mountGlass(el, el.parentElement!));
}, { flush: "post" });

// ---------------------------------------------------------------------------
// Rails
// ---------------------------------------------------------------------------

const columns = computed(() => sides.map(side => {
  const ids = state.info ? desk.prefs[side].filter(available) : [];
  // A tool opened without a shortcut has a circle for as long as it is open.
  const shown = frame.value[side]?.tool;
  if (shown && !ids.includes(shown) && drag.value?.tool !== shown) ids.push(shown);
  return { side, ids, ...rail(side, ids.length, frame.value, desk.height, desk.prefs.heights[side]) };
}));
const column = (side: Side) => columns.value.find(c => c.side === side)!;

const addable = computed(() => toolIds.filter(id =>
  !tools[id].fixed && available(id) && !desk.prefs.left.includes(id) && !desk.prefs.right.includes(id)));
const changed = computed(() => JSON.stringify(desk.prefs) !== JSON.stringify(defaults()));
const unusable = (id: Tool) => !!tools[id].view && state.openKind !== "text";

function pin(id: Tool) {
  savePrefs(moveTool(desk.prefs, id, tools[id].side));
}
function unpin(id: Tool) {
  closeTool(id);
  savePrefs(moveTool(desk.prefs, id, "hidden"));
}

// Counts what Review lists, online or not. There is no count until a review has been seen.
watch(() => groups.value.Open.length, count =>
  setBadge("review", count, count === 1 ? "1 open comment" : `${count} open comments`), { immediate: true });
function circleLabel(id: Tool) {
  const badge = desk.badges[id];
  return badge ? `${tools[id].label}, ${badge.label}` : tools[id].label;
}

// ---------------------------------------------------------------------------
// Dragging
// ---------------------------------------------------------------------------

const bin = ref<HTMLElement>();
let hold: number | undefined;
let offEscape = () => {};
const drag = ref<{
  tool?: Tool; side: Side; startX: number; startY: number; x: number; y: number;
  both: boolean; moving: boolean; held: boolean; removing: boolean; initial: typeof desk.prefs;
}>();

function start(e: PointerEvent, side: Side, tool?: Tool) {
  if (e.button !== 0 || drag.value || !e.isPrimary || (tool && !desk.prefs[side].includes(tool))) return;
  (e.currentTarget as HTMLElement).parentElement!.setPointerCapture(e.pointerId);
  drag.value = { tool, side, startX: e.clientX, startY: e.clientY, x: e.clientX, y: e.clientY,
    both: e.shiftKey, moving: false, held: false, removing: false, initial: desk.prefs };
  offEscape = onEscape(() => finish(true));
  if (tool) hold = window.setTimeout(() => {
    if (drag.value) drag.value.held = true;
  }, 250);
}

function slide(side: Side, dy: number, both: boolean, initial = desk.prefs) {
  const at = (s: Side) => rail(s, column(s).ids.length, frame.value, desk.height, initial.heights[s]);
  const group = sides.filter(s => both || s === side);
  const far = side === "left" ? "right" : "left";
  const heights = { ...initial.heights };
  const delta = Math.max(...group.map(s => 74 - at(s).y), Math.min(dy, ...group.map(s => at(s).end - at(s).y)));
  for (const s of group) {
    const y = at(s).y + delta;
    heights[s] = (!both && column(far).ids.length && Math.abs(y - at(far).y) < 8 ? at(far).y : y) / desk.height;
  }
  desk.prefs = { ...initial, heights };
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
    desk.prefs = d.initial;
    return;
  }
  const col = column(e.clientX < frame.value.start + frame.value.span / 2 ? "left" : "right");
  const row = Math.max(0, Math.round((e.clientY - col.y) / pitch));
  const visible = col.ids.filter(id => id !== d.tool);
  const index = d.initial[col.side].filter(id => id !== d.tool).indexOf(visible[row]);
  desk.prefs = moveTool(d.initial, d.tool, col.side, index < 0 ? undefined : index);
}

function finish(cancel = false) {
  const d = drag.value;
  clearTimeout(hold);
  offEscape();
  drag.value = undefined;
  if (!d) return;
  if (cancel) desk.prefs = d.initial;
  else if (d.tool && d.removing) unpin(d.tool);
  else if (d.moving) savePrefs();
  else if (d.tool && !d.held) toggleTool(d.tool);
}
const showBin = computed(() => drag.value?.tool && (drag.value.held || drag.value.moving));

// A click that did not come through the drag: from the keyboard, or on a circle that can't move.
function click(e: MouseEvent, id: Tool, side: Side) {
  if (!e.detail || !desk.prefs[side].includes(id)) toggleTool(id);
}

// ---------------------------------------------------------------------------
// Panels
// ---------------------------------------------------------------------------

/** The PDF stays mounted once it has been seen, and so keeps its page. */
const proof = ref<{ root: string; side: Side; width: number }>();
watch(frame, ({ left, right, lw, rw }) => {
  const side = left?.tool === "pdf" ? "left" : right?.tool === "pdf" ? "right" : undefined;
  if (side && state.info) proof.value = { root: state.info.root, side, width: side === "left" ? lw : rw };
}, { immediate: true });

const circles: Partial<Record<Tool, number>> = {};
const panels = computed(() => {
  const open = sides.flatMap(side => {
    const drawn = frame.value[side];
    if (!drawn) return [];
    const { tool, grown, leaving, covering } = drawn;
    const { ids, y } = column(side);
    const row = ids.indexOf(tool);
    // While its circle is being dragged the panel stays where it was.
    if (row >= 0) circles[tool] = y + row * pitch;
    return [{
      tool, side, grown, leaving, hidden: false, ...panelBox(frame.value, side),
      circle: circles[tool] ?? y, mirrored: (side === "left") !== covering,
    }];
  });
  const kept = proof.value;
  if (kept && kept.root === state.info?.root && !open.some(p => p.tool === "pdf")) {
    open.push({
      tool: "pdf", side: kept.side, grown: 1, leaving: false, hidden: true, x: 0, width: kept.width,
      circle: 200, mirrored: false,
    });
  }
  return open;
});
// Tabs of one view stay mounted, and nothing outlives its project.
const panelKey = (id: Tool, side: Side) => `${state.info?.root ?? ""}:${tools[id].view ? tools[id].view + side : id}`;

onMounted(() => {
  transparency.addEventListener("change", updateTransparency);
  window.addEventListener("resize", resize);
});
onBeforeUnmount(() => {
  clearTimeout(hold);
  offEscape();
  transparency.removeEventListener("change", updateTransparency);
  window.removeEventListener("resize", resize);
});
</script>

<template>
  <div ref="element" class="desk" :class="{ moving: drag?.moving }"
    @pointermove="move" @pointerup="$event.isPrimary && finish()" @pointercancel="finish(true)" @lostpointercapture="finish(true)">
    <LayerShell v-for="p in panels" :key="panelKey(p.tool, p.side)" v-bind="p" :height="desk.height">
      <ToolHost :id="p.tool" kind="panel" :side="p.side" />
    </LayerShell>

    <template v-for="col in columns" :key="col.side">
      <button v-if="col.ids.length && state.info" class="grip" :style="{ left: col.x+'px', top: col.y-36+'px' }"
        :title="'Move '+col.side+' shortcuts · Shift moves both'" :aria-label="'Move '+col.side+' shortcuts'"
        @pointerdown="start($event, col.side)"
        @keydown.up.prevent="slide(col.side, -16, $event.shiftKey); savePrefs()"
        @keydown.down.prevent="slide(col.side, 16, $event.shiftKey); savePrefs()" />
      <button v-for="(id, i) in col.ids" :key="id" :ref="setPlace(`circle:${id}`)" class="point"
        :class="{ target: drag?.moving && drag.tool === id, joined: frame[col.side]?.tool === id,
          on: popover?.base.tool === id || (id === 'incognito' && state.incognito) }"
        :data-glass="frame[col.side]?.tool === id ? undefined : ''"
        :style="{ left: col.x+'px', top: col.y+i*pitch+'px' }"
        :title="(isOpen(id) ? 'Close ' : '')+tools[id].label" :aria-label="circleLabel(id)" :aria-expanded="isOpen(id)"
        :disabled="unusable(id) && !isOpen(id)"
        @pointerdown="start($event, col.side, id)" @click="click($event, id, col.side)"
        @keydown.delete.prevent="unpin(id)">
        <Icon :name="tools[id].icon" :fill="isOpen(id)" :size="21" />
        <span v-if="desk.badges[id]" class="badge" aria-hidden="true">{{ desk.badges[id]!.count > 99 ? "99+" : desk.badges[id]!.count }}</span>
      </button>
    </template>
    <div v-if="drag?.moving && drag.tool" class="point ghost" :style="{ left: drag.x+'px', top: drag.y+'px' }">
      <Icon :name="tools[drag.tool].icon" :size="21" />
    </div>

    <Dropdown v-if="state.info" class="add" label="Add to desk" :width="228"
      :style="{ left: columns[0].x+'px', top: columns[0].y+columns[0].ids.length*pitch+'px' }">
      <template #trigger="{ toggle, open }">
        <button class="point" :class="{ on: open }" data-glass title="Add to desk" aria-label="Add to desk" aria-haspopup="menu"
          :aria-expanded="open" @click="showSource(); toggle()">
          <Icon name="add" :size="21" />
        </button>
      </template>
      <p class="menu-note">Add to desk</p>
      <MenuItem v-for="id in addable" :key="id" :icon="tools[id].icon" @select="pin(id)">{{ tools[id].label }}</MenuItem>
      <template v-if="changed">
        <div class="menu-gap" />
        <MenuItem icon="restart_alt" @select="resetPrefs">Reset shortcuts</MenuItem>
      </template>
    </Dropdown>

    <button class="float theme-switch" :title="themeLabel" :aria-label="themeLabel" @click="settings.overallTheme = nextTheme">
      <Icon :name="nextTheme === 'light' ? 'light_mode' : 'dark_mode'" :size="20" />
    </button>
    <div class="corner">
      <div v-if="drag?.tool" ref="bin" class="bin" :style="{ visibility: showBin ? 'visible' : 'hidden' }" :class="{ removing: drag?.removing }" title="Remove shortcut">
        <Icon name="delete" />
      </div>
      <button v-if="!showBin && (desk.left || desk.right || popover)" class="float clear" data-glass-front title="Clear desk (⇧Esc)" @click="clearDesk">Clear desk</button>
    </div>
    <!-- The title is out of sight under a covering panel, and this must not be. -->
    <span v-if="state.incognito && !frame.paper" class="local-only" :class="{ beside: windowControls }">Local only</span>
  </div>
</template>

<style scoped>
.desk { position:absolute; inset:0; z-index:5; pointer-events:none; color:var(--ink); }
.desk button { pointer-events:auto; }
.point, .grip {
  position:absolute; z-index:20; translate:-50% -50%; width:42px; display:grid; place-items:center; touch-action:none;
  color:var(--muted-ink);
}
.point {
  height:42px; border-radius:50%; cursor:grab; color:var(--ink);
  background:color-mix(in srgb, var(--panel) 92%, transparent);
  border:1px solid color-mix(in srgb, var(--panel-edge) 78%, var(--panel));
  box-shadow:inset 0 1px 1px var(--glint), 0 2px 5px #112d2417;
  -webkit-backdrop-filter:blur(14px); backdrop-filter:blur(14px);
  transition:scale .2s ease;
}
.desk.moving .point:not(.ghost) { transition:top .2s ease; }
.point:not(.joined, .ghost):hover { color:var(--action-ink); border-color:var(--action-ink); }
.point:not(.joined):active { scale:.94; }
.point.on { background:var(--selected); color:var(--focus); border-color:var(--focus); }
.point.joined { background:none; border-color:transparent; box-shadow:none; -webkit-backdrop-filter:none; backdrop-filter:none; color:var(--action-ink); }
.point:disabled { cursor:default; }
.point:disabled > :deep(.material-symbols-outlined) { opacity:.45; }
.badge {
  position:absolute; top:-5px; right:-4px; min-width:18px; padding:0 4px; border-radius:20px;
  background:#138654; color:white; box-shadow:0 0 0 2px var(--app-bg);
  font:650 11px/18px -apple-system, system-ui, sans-serif; text-align:center; font-variant-numeric:tabular-nums;
}
.grip { height:22px; cursor:ns-resize; }
.grip:before { content:""; width:18px; height:4px; background:currentColor; border-radius:3px; }
.grip:hover { color:var(--action-ink); }
.target { outline:1px dashed currentColor; opacity:.45; }
.ghost { z-index:50; transition:none; background:var(--popover); color:var(--action-ink); }
.add { position:absolute; z-index:20; }
.add .point { cursor:pointer; }

.float {
  height:40px; border-radius:20px; font-size:13px; color:var(--ink); background:var(--float);
  box-shadow:inset 0 0 0 1px var(--float-edge), var(--float-shadow);
  -webkit-backdrop-filter:blur(13px) saturate(130%); backdrop-filter:blur(13px) saturate(130%);
}
.float:hover { color:var(--action-ink); background:var(--popover); }
.theme-switch { position:absolute; left:32px; bottom:34px; z-index:31; width:40px; display:grid; place-items:center; }
.corner { position:absolute; right:32px; bottom:34px; z-index:31; }
.clear { padding:0 14px; }
.bin {
  position:absolute; right:0; bottom:0; display:grid; place-items:center; width:56px; height:56px; border-radius:50%;
  color:var(--bad); background:var(--popover); border:1px solid var(--popover-edge); box-shadow:var(--popover-shadow);
}
.bin.removing { color:white; background:#af332a; }
.local-only { position:absolute; z-index:31; left:28px; top:12px; font-size:12px; font-weight:550; color:var(--action-ink); }
.local-only.beside { top:50px; }

/* AppKit draws the loose circles and Clear desk, so WebKit only keeps their edge and label. */
.native-glass .point[data-glass]:not(.on) { background:transparent; -webkit-backdrop-filter:none; backdrop-filter:none; }
.native-front .clear { background:transparent; color:transparent; -webkit-backdrop-filter:none; backdrop-filter:none; }
@media (prefers-reduced-transparency: reduce) {
  .point:not(.joined, .on), .float { background:var(--popover); -webkit-backdrop-filter:none; backdrop-filter:none; }
}
@media (prefers-reduced-motion: reduce) {
  .desk .point { transition:none; }
}
</style>
