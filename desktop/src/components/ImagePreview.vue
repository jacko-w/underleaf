<script setup lang="ts">
// A figure, large, in the panel. Closing it brings back whatever it took the place of.
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { desk, showSource } from "../lib/desk";
import { useHost } from "../lib/host";
import { imagePreview, imageUrl } from "../lib/imagePreview";
import { tools } from "../lib/layers";
import { captionFor } from "../lib/references";
import { state } from "../lib/state";
import Btn from "./Btn.vue";
import Icon from "./Icon.vue";
import Panel from "./Panel.vue";

const host = useHost();
const src = ref("");
const failed = ref(false);
/** Times the width that fits. */
const zoom = ref(1);
const view = ref<HTMLDivElement>();

const caption = computed(() => imagePreview.value ? captionFor(imagePreview.value.path, state.texts) : "");
const previous = computed(() => {
  const tool = desk.before?.same ?? desk.before?.far;
  return host.kind === "panel" && tool ? tools[tool].label : undefined;
});

function release() {
  if (src.value) URL.revokeObjectURL(src.value);
  src.value = "";
}

async function load() {
  const figure = imagePreview.value;
  release();
  failed.value = false;
  zoom.value = 1;
  if (!figure) return;
  try {
    const url = await imageUrl(figure.path);
    if (imagePreview.value === figure) src.value = url;
    else URL.revokeObjectURL(url);
  } catch {
    if (imagePreview.value === figure) failed.value = true;
  }
}
watch(imagePreview, load, { immediate: true });

function setZoom(next: number) {
  const box = view.value;
  const before = zoom.value;
  zoom.value = Math.min(6, Math.max(1, next));
  if (!box) return;
  // What is in the middle stays there.
  const by = zoom.value / before;
  const x = (box.scrollLeft + box.clientWidth / 2) * by - box.clientWidth / 2;
  const y = (box.scrollTop + box.clientHeight / 2) * by - box.clientHeight / 2;
  requestAnimationFrame(() => box.scrollTo(x, y));
}
function onWheel(event: WheelEvent) {
  // A pinch arrives as ctrl+wheel.
  if (!event.ctrlKey) return;
  event.preventDefault();
  setZoom(zoom.value * Math.exp(-event.deltaY / 100));
}
function keys(event: KeyboardEvent) {
  if (event.metaKey || event.ctrlKey) return;
  if (event.key === "+" || event.key === "=") setZoom(zoom.value * 1.25);
  else if (event.key === "-") setZoom(zoom.value / 1.25);
  else if (event.key === "0") setZoom(1);
  else return;
  event.preventDefault();
}
/** Dragging moves a figure that is larger than its frame. */
function pan(event: PointerEvent) {
  const box = view.value;
  if (!box || zoom.value === 1 || event.button !== 0) return;
  box.setPointerCapture(event.pointerId);
  const from = { x: event.clientX + box.scrollLeft, y: event.clientY + box.scrollTop };
  const move = (next: PointerEvent) => box.scrollTo(from.x - next.clientX, from.y - next.clientY);
  box.addEventListener("pointermove", move);
  box.addEventListener("lostpointercapture", () => box.removeEventListener("pointermove", move), { once: true });
}

function edit() {
  const figure = imagePreview.value;
  if (host.kind === "dialog") host.close();
  showSource();
  figure?.edit?.();
}

onBeforeUnmount(release);
</script>

<template>
  <Panel title="Figure" width="84vw" :back="previous" @back="host.close()">
    <template v-if="imagePreview">
      <p v-if="failed" role="alert">Couldn’t load this image.</p>
      <p v-else-if="!src" role="status">Loading image…</p>
      <figure>
        <div v-if="src && !failed" class="frame">
          <div ref="view" class="view" :class="{ zoomed: zoom > 1 }" tabindex="0" :aria-label="`${imagePreview.path}. Plus and minus zoom`"
            @wheel="onWheel" @keydown="keys" @pointerdown="pan">
            <img :src="src" :alt="caption || imagePreview.path" :style="{ width: `${zoom * 100}%`, maxHeight: zoom > 1 ? 'none' : undefined }"
              draggable="false" @error="failed = true" />
          </div>
          <div role="toolbar" aria-label="Zoom" class="zoom">
            <button title="Zoom out" :disabled="zoom <= 1" @click="setZoom(zoom / 1.25)"><Icon name="remove" :size="18" /></button>
            <button class="level" title="Fit" @click="setZoom(1)">{{ zoom === 1 ? "Fit" : `${Math.round(zoom * 100)}%` }}</button>
            <button title="Zoom in" :disabled="zoom >= 6" @click="setZoom(zoom * 1.25)"><Icon name="add" :size="18" /></button>
          </div>
        </div>
        <figcaption>
          <p v-if="caption" class="caption">{{ caption }}</p>
          <p class="path">{{ imagePreview.path }}</p>
        </figcaption>
      </figure>
    </template>
    <template v-if="imagePreview?.edit" #actions><Btn @click="edit">Edit source</Btn></template>
  </Panel>
</template>

<style scoped>
.frame { position:relative; }
/* Figures are drawn for paper, in either theme. */
.view { max-height:calc(100vh - 230px); overflow:auto; border-radius:15px; background:white; padding:12px; color-scheme:light; }
.view.zoomed { height:calc(100vh - 230px); cursor:grab; }
.view.zoomed:active { cursor:grabbing; }
img { display:block; max-width:none; max-height:calc(100vh - 254px); object-fit:contain; margin:auto; }
.zoom {
  position:absolute; top:8px; right:8px; display:flex; height:32px; align-items:center; padding:0 3px; border-radius:16px;
  color:var(--ink); background:var(--float); box-shadow:inset 0 0 0 1px var(--float-edge), var(--float-shadow);
  font-size:12px; font-variant-numeric:tabular-nums;
}
.zoom button { display:grid; min-width:26px; height:26px; place-items:center; border-radius:13px; }
.zoom button:hover:enabled { background:var(--hover); }
.zoom button:disabled { opacity:.35; }
.zoom .level { min-width:42px; }
@media (hover:hover) {
  .zoom { opacity:0; }
  .frame:hover .zoom, .zoom:focus-within, .view:focus-visible + .zoom { opacity:1; }
}
@media (prefers-reduced-motion: no-preference) {
  .zoom { transition:opacity .14s ease; }
}
/* Classic's dialog is shorter than the window, and the caption stays in it. */
.classic-dialog .view { max-height:calc(80vh - 170px); }
.classic-dialog .view.zoomed { height:calc(80vh - 170px); }
.classic-dialog img { max-height:calc(80vh - 194px); }
.classic-dialog .view.zoomed img { max-height:none; }
figcaption { margin:10px 4px 0; overflow-wrap:anywhere; }
.caption { font-size:14px; }
.path { margin-top:2px; font-size:12px; color:var(--muted-ink); }
</style>
