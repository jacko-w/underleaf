<script setup lang="ts">
// Continuous-scroll PDF.js viewer with lazy page rendering, a selectable text layer,
// SyncTeX highlights and double-click inverse search.
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import * as pdfjs from "pdfjs-dist/legacy/build/pdf.mjs";
import workerUrl from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";
import type { PDFDocumentLoadingTask, PDFDocumentProxy, RenderTask } from "pdfjs-dist/legacy/build/pdf.mjs";
import type { PdfLocation } from "../lib/ipc";
import { findInPage, indexPage, type PageIndex, type PageMatch } from "../lib/pdfFind";

pdfjs.GlobalWorkerOptions.workerSrc = workerUrl;

export type ZoomMode = "fit-width" | "fit-page" | number;
export interface ViewerState {
  page: number;
  numPages: number;
  scale: number;
  mode: ZoomMode;
}

const props = defineProps<{
  data: Uint8Array | null;
  version: number;
  compact?: boolean;
  highlights?: PdfLocation[];
  highlightVersion?: number;
}>();
const emit = defineEmits<{
  state: [s: ViewerState];
  inverse: [page: number, x: number, y: number];
  found: [index: number, total: number];
}>();

const ZOOM_STEPS = [0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3, 4, 5];
const PAGE_GAP = 12;
const margin = props.compact ? 0 : 16;

interface PageSlot {
  el: HTMLDivElement;
  width: number; // PDF points at scale 1
  height: number;
  top: number; // cached offsetTop in px
  heightPx: number; // cached offsetHeight in px
  renderedScale: number | null;
  task: RenderTask | null;
  textLayer: pdfjs.TextLayer | null;
  textDivs: HTMLElement[] | null; // set once the text layer on screen is complete
}

const scroller = ref<HTMLDivElement>();
const pagesHost = ref<HTMLDivElement>();
const loading = ref(false);
const loadError = ref<string | null>(null);
const pageCount = ref(0);
/** Wider than the fit, so it scrolls sideways too. */
const zoomed = ref(false);

let doc: PDFDocumentProxy | null = null;
let docTask: PDFDocumentLoadingTask | null = null;
let slots: PageSlot[] = [];
let scale = 1;
let mode: ZoomMode = "fit-width";
let currentPage = 1;
let loadToken = 0;
let rafPending = false;
let zoomRenderTimer: ReturnType<typeof setTimeout> | undefined;
let lastEmitted: ViewerState | null = null;

function emitState() {
  const numPages = slots.length;
  if (
    lastEmitted &&
    lastEmitted.page === currentPage &&
    lastEmitted.numPages === numPages &&
    lastEmitted.scale === scale &&
    lastEmitted.mode === mode
  ) {
    return;
  }
  lastEmitted = { page: currentPage, numPages, scale, mode };
  emit("state", lastEmitted);
}

// ---------------------------------------------------------------------------
// Loading
// ---------------------------------------------------------------------------

async function load(data: Uint8Array) {
  const token = ++loadToken;
  loading.value = true;
  loadError.value = null;
  // Keep the reader's place across recompiles, like Overleaf.
  const sc = scroller.value;
  if (!sc) return;
  const anchor = slots.length ? { page: currentPage, offset: offsetWithinPage(currentPage) } : null;
  try {
    const task = pdfjs.getDocument({ data: data.slice() });
    const next = await task.promise;
    if (token !== loadToken) {
      void task.destroy();
      return;
    }
    const sizes = await pageSizes(next);
    if (token !== loadToken) {
      void task.destroy();
      return;
    }
    const oldTask = docTask;
    doc = next;
    docTask = task;
    buildSlots(sizes);
    computeFitScale();
    layout();
    if (anchor && anchor.page <= slots.length) {
      sc.scrollTop = pageTop(anchor.page) + anchor.offset * scale;
    }
    scheduleRender();
    void oldTask?.destroy();
    if (findQuery) void runFind(false);
  } catch (e) {
    if (token === loadToken) loadError.value = e instanceof Error ? e.message : String(e);
  } finally {
    if (token === loadToken) loading.value = false;
  }
}

type Size = { width: number; height: number };

/**
 * Page sizes for layout. Recompiles usually keep the page count and size, so the previous
 * sizes are reused; long new documents assume every page is as large as the first one and
 * correct the odd page when it is rendered. Short documents are measured exactly.
 */
async function pageSizes(next: PDFDocumentProxy): Promise<Size[]> {
  const vp = (await next.getPage(1)).getViewport({ scale: 1 });
  const first = { width: vp.width, height: vp.height };
  const sameAsBefore = slots.length === next.numPages && slots[0]?.width === first.width && slots[0]?.height === first.height;
  if (sameAsBefore) return slots.map((s) => ({ width: s.width, height: s.height }));
  if (next.numPages > 40) return Array.from({ length: next.numPages }, () => ({ ...first }));
  return Promise.all(
    Array.from({ length: next.numPages }, async (_, i) => {
      const v = (await next.getPage(i + 1)).getViewport({ scale: 1 });
      return { width: v.width, height: v.height };
    }),
  );
}

function buildSlots(sizes: Size[]) {
  slots.forEach((s) => {
    s.task?.cancel();
    s.textLayer?.cancel();
  });
  const host = pagesHost.value!;
  // Reuse existing page elements so the old rendering stays visible until replaced.
  const oldEls = slots.map((s) => s.el);
  slots = sizes.map((size, i) => {
    let el = oldEls[i];
    if (!el) {
      el = document.createElement("div");
      el.className = "pdf-page";
      el.dataset.page = String(i + 1);
      host.appendChild(el);
    }
    return { el, ...size, top: 0, heightPx: 0, renderedScale: null, task: null, textLayer: null, textDivs: null };
  });
  oldEls.slice(sizes.length).forEach((el) => el.remove());
  pageCount.value = slots.length;
}

// ---------------------------------------------------------------------------
// Layout & rendering
// ---------------------------------------------------------------------------

function computeFitScale() {
  const sc = scroller.value;
  if (!sc?.clientWidth || !slots.length || typeof mode === "number") return;
  const maxW = Math.max(...slots.map((s) => s.width));
  const availW = sc.clientWidth - 2 * margin;
  const fitW = availW / maxW;
  if (mode === "fit-width") scale = fitW;
  else {
    const maxH = Math.max(...slots.map((s) => s.height));
    scale = Math.min(fitW, (sc.clientHeight - 2 * margin) / maxH);
  }
  if (!props.compact) scale = Math.max(0.1, scale);
}

function layout() {
  let y = margin;
  for (const s of slots) {
    const w = Math.floor(s.width * scale);
    const h = Math.floor(s.height * scale);
    s.el.style.width = `${w}px`;
    s.el.style.height = `${h}px`;
    s.el.style.setProperty("--scale-factor", String(scale));
    s.el.style.setProperty("--total-scale-factor", String(scale));
    s.top = y;
    s.heightPx = h;
    y += h + PAGE_GAP;
  }
  drawHighlights(false);
  emitState();
}

function pageTop(page: number): number {
  const s = slots[page - 1];
  return s ? s.top - margin : 0;
}

function offsetWithinPage(page: number): number {
  const sc = scroller.value;
  return sc ? (sc.scrollTop - pageTop(page)) / scale : 0;
}

function scheduleRender() {
  if (rafPending) return;
  rafPending = true;
  requestAnimationFrame(() => {
    rafPending = false;
    renderVisible();
  });
}

/** Pages to render next, nearest to the reader first; processed one at a time. */
let renderQueue: number[] = [];
let rendering = false;

function renderVisible() {
  const sc = scroller.value;
  if (!sc || !doc) return;
  const keepTop = sc.scrollTop - sc.clientHeight;
  const keepBottom = sc.scrollTop + sc.clientHeight * 2;
  // Beyond this distance a rendered page is dropped (its image, not its place in the layout):
  // long documents would otherwise keep every page they ever showed in memory.
  const dropTop = sc.scrollTop - sc.clientHeight * 4;
  const dropBottom = sc.scrollTop + sc.clientHeight * 5;
  const mid = sc.scrollTop + sc.clientHeight / 3;
  const wanted: { i: number; d: number }[] = [];
  for (let i = 0; i < slots.length; i++) {
    const s = slots[i];
    const t = s.top;
    const b = t + s.heightPx;
    if (t <= mid && b + PAGE_GAP > mid) currentPage = i + 1;
    if (b >= keepTop && t <= keepBottom) {
      if (s.renderedScale !== scale) wanted.push({ i, d: Math.abs((t + b) / 2 - mid) });
    } else if ((b < dropTop || t > dropBottom) && s.renderedScale !== null) {
      releasePage(s);
    }
  }
  renderQueue = wanted.sort((a, b) => a.d - b.d).map((w) => w.i);
  emitState();
  void drainQueue();
}

function releasePage(slot: PageSlot) {
  slot.task?.cancel();
  slot.textLayer?.cancel();
  slot.task = null;
  slot.textLayer = null;
  slot.textDivs = null;
  slot.renderedScale = null;
  slot.el.querySelectorAll(".pdf-canvas, .textLayer, .pdf-find-highlight").forEach((n) => {
    if (n instanceof HTMLCanvasElement) n.width = n.height = 0; // free the bitmap now
    n.remove();
  });
}

/** Renders queued pages sequentially, yielding between pages so typing stays responsive. */
async function drainQueue() {
  if (rendering) return;
  rendering = true;
  try {
    let sliceStart = performance.now();
    while (renderQueue.length) {
      const index = renderQueue.shift()!;
      await renderPage(index);
      if (renderQueue.length && performance.now() - sliceStart > 8) {
        await new Promise<void>((r) => requestAnimationFrame(() => r()));
        sliceStart = performance.now();
      }
    }
  } finally {
    rendering = false;
  }
}

async function renderPage(index: number) {
  const slot = slots[index];
  if (!doc || !slot || slot.renderedScale === scale) return;
  const renderScale = scale;
  const currentDoc = doc;
  slot.renderedScale = renderScale;
  slot.task?.cancel();
  slot.textLayer?.cancel();

  const page = await currentDoc.getPage(index + 1);
  if (doc !== currentDoc || slot.renderedScale !== renderScale) return;
  // Long documents were laid out with the first page's size: fix this page if it differs.
  const natural = page.getViewport({ scale: 1 });
  if (Math.abs(natural.width - slot.width) > 0.5 || Math.abs(natural.height - slot.height) > 0.5) {
    const sc = scroller.value;
    const offset = offsetWithinPage(currentPage);
    slot.width = natural.width;
    slot.height = natural.height;
    if (props.compact && sc && mode === "fit-width" && natural.width * scale > sc.clientWidth) {
      setScale(scale, "fit-width");
      if (scale !== renderScale) return;
    }
    layout();
    if (sc) sc.scrollTop = pageTop(currentPage) + offset * scale;
  }
  const viewport = page.getViewport({ scale: renderScale });
  const dpr = window.devicePixelRatio || 1;
  const canvas = document.createElement("canvas");
  canvas.width = Math.floor(viewport.width * dpr);
  canvas.height = Math.floor(viewport.height * dpr);
  canvas.style.width = `${Math.floor(viewport.width)}px`;
  canvas.style.height = `${Math.floor(viewport.height)}px`;
  canvas.className = "pdf-canvas";

  const task = page.render({
    canvas,
    viewport,
    transform: dpr !== 1 ? [dpr, 0, 0, dpr, 0, 0] : undefined,
  });
  slot.task = task;
  try {
    await task.promise;
  } catch {
    return; // cancelled by a newer render
  }
  if (doc !== currentDoc || slot.renderedScale !== renderScale) {
    canvas.width = canvas.height = 0;
    return;
  }

  const textDiv = document.createElement("div");
  textDiv.className = "textLayer";
  const textLayer = new pdfjs.TextLayer({ textContentSource: page.streamTextContent(), container: textDiv, viewport });
  slot.textLayer = textLayer;

  // Swap the new rendering in only once it is complete, so recompiles don't flash.
  slot.el.querySelectorAll(".pdf-canvas, .textLayer").forEach((n) => {
    if (n instanceof HTMLCanvasElement) n.width = n.height = 0;
    n.remove();
  });
  slot.textDivs = null;
  slot.el.prepend(canvas);
  slot.el.appendChild(textDiv);
  textLayer.render().then(() => {
    if (slots[index] !== slot || slot.textLayer !== textLayer) return;
    slot.textDivs = textLayer.textDivs;
    drawMatches(index);
  }).catch(() => undefined);
}

function setScale(next: number, nextMode: ZoomMode, debounceRender = false) {
  const sc = scroller.value;
  if (!sc) return; // unmounted (e.g. a resize timer firing after the project closed)
  // Anchor the top visible page even when the page indicator is already
  // tracking the next page a third of the way down the viewport.
  let page = currentPage;
  if (props.compact) {
    while (page > 1 && pageTop(page) > sc.scrollTop) page--;
    while (page < slots.length && pageTop(page + 1) <= sc.scrollTop) page++;
  }
  const offset = offsetWithinPage(page);
  zoomed.value = typeof nextMode === "number";
  if (!zoomed.value) sc.scrollLeft = 0;
  mode = nextMode;
  scale = Math.min(5, Math.max(0.1, next));
  if (typeof nextMode !== "number") computeFitScale();
  layout();
  sc.scrollTop = pageTop(page) + offset * scale;
  clearTimeout(zoomRenderTimer);
  if (debounceRender) {
    zoomRenderTimer = setTimeout(scheduleRender, 110);
  } else {
    scheduleRender();
  }
}

// ---------------------------------------------------------------------------
// Public API (used by the PDF toolbar)
// ---------------------------------------------------------------------------

function zoomIn() {
  const next = ZOOM_STEPS.find((z) => z > scale + 0.001) ?? scale;
  setScale(next, next);
}
function zoomOut() {
  const next = [...ZOOM_STEPS].reverse().find((z) => z < scale - 0.001) ?? scale;
  setScale(next, next);
}
function setZoom(m: ZoomMode) {
  setScale(typeof m === "number" ? m : scale, m);
}
function gotoPage(page: number) {
  const p = Math.min(Math.max(1, page), slots.length);
  scroller.value?.scrollTo({ top: pageTop(p) });
}

// ---------------------------------------------------------------------------
// Find
// ---------------------------------------------------------------------------

const pageTexts = new WeakMap<PDFDocumentProxy, Map<number, PageIndex>>();
let findQuery = "";
let findToken = 0;
let matches: (PageMatch & { page: number })[] = [];
let active = -1;
let pendingReveal = false;

async function pageText(from: PDFDocumentProxy, page: number): Promise<PageIndex> {
  let pages = pageTexts.get(from);
  if (!pages) pageTexts.set(from, (pages = new Map()));
  let index = pages.get(page);
  if (!index) {
    const content = await (await from.getPage(page)).getTextContent();
    index = indexPage(content.items.flatMap((item) => ("str" in item ? [item] : [])));
    pages.set(page, index);
  }
  return index;
}

/** A new query starts at the current page; after a recompile the reader stays where they are. */
async function runFind(reveal: boolean) {
  const token = ++findToken;
  const load = loadToken;
  const from = doc;
  const previous = active;
  matches = [];
  active = -1;
  drawAllMatches();
  if (!from || !findQuery) return emit("found", 0, 0);
  const found: typeof matches = [];
  try {
    for (let page = 1; page <= from.numPages; page++) {
      const index = await pageText(from, page);
      if (token !== findToken || load !== loadToken) return;
      for (const match of findInPage(index, findQuery)) found.push({ page, ...match });
    }
  } catch {
    if (token === findToken && load === loadToken) emit("found", 0, 0);
    return;
  }
  matches = found;
  if (found.length) {
    active = reveal
      ? Math.max(0, found.findIndex((m) => m.page >= currentPage))
      : Math.min(Math.max(0, previous), found.length - 1);
  }
  emit("found", active + 1, found.length);
  drawAllMatches();
  if (reveal) revealActive();
}

function find(query: string) {
  findQuery = query;
  active = -1;
  void runFind(true);
}

function findNext(step: number) {
  if (!matches.length) return;
  active = (active + step + matches.length) % matches.length;
  emit("found", active + 1, matches.length);
  drawAllMatches();
  revealActive();
}

function clearFind() {
  find("");
}

function drawAllMatches() {
  slots.forEach((_, i) => drawMatches(i));
}

function drawMatches(index: number) {
  const slot = slots[index];
  slot.el.querySelectorAll(".pdf-find-highlight").forEach((n) => n.remove());
  const divs = slot.textDivs;
  if (!divs) return;
  const bounds = slot.el.getBoundingClientRect();
  if (!bounds.width) return;
  const range = document.createRange();
  matches.forEach((match, i) => {
    if (match.page !== index + 1) return;
    // One range per text item: a range across items would also cover whole element boxes.
    for (let item = match.start.item; item <= match.end.item; item++) {
      const node = divs[item]?.firstChild;
      if (!node) continue;
      const length = node.textContent?.length ?? 0;
      range.setStart(node, item === match.start.item ? Math.min(match.start.offset, length) : 0);
      range.setEnd(node, item === match.end.item ? Math.min(match.end.offset, length) : length);
      for (const rect of range.getClientRects()) {
        const el = document.createElement("div");
        el.className = i === active ? "pdf-find-highlight active" : "pdf-find-highlight";
        el.style.left = `${(100 * (rect.left - bounds.left)) / bounds.width}%`;
        el.style.top = `${(100 * (rect.top - bounds.top)) / bounds.height}%`;
        el.style.width = `${(100 * rect.width) / bounds.width}%`;
        el.style.height = `${(100 * rect.height) / bounds.height}%`;
        slot.el.appendChild(el);
      }
    }
  });
  if (pendingReveal && matches[active]?.page === index + 1) scrollToActive();
}

function scrollToActive() {
  const sc = scroller.value;
  const el = pagesHost.value?.querySelector<HTMLElement>(".pdf-find-highlight.active");
  if (!sc || !el) return;
  pendingReveal = false;
  const page = el.parentElement as HTMLElement;
  const left = page.offsetLeft + el.offsetLeft;
  const visible = left >= sc.scrollLeft && left + el.offsetWidth <= sc.scrollLeft + sc.clientWidth;
  sc.scrollTo({
    top: page.offsetTop + el.offsetTop - sc.clientHeight / 3,
    left: visible ? sc.scrollLeft : left - sc.clientWidth / 2,
  });
}

/** Scrolls to the active match, first bringing its page into view if it isn't drawn yet. */
function revealActive() {
  const match = matches[active];
  if (!match) return;
  pendingReveal = true;
  if (slots[match.page - 1]?.textDivs) scrollToActive();
  else scroller.value?.scrollTo({ top: pageTop(match.page) });
}

defineExpose({ zoomIn, zoomOut, setZoom, gotoPage, find, findNext, clearFind });

// ---------------------------------------------------------------------------
// SyncTeX
// ---------------------------------------------------------------------------

function drawHighlights(scrollIntoView: boolean) {
  pagesHost.value?.querySelectorAll(".synctex-highlight").forEach((n) => n.remove());
  const boxes = props.highlights ?? [];
  if (!boxes.length) return;
  let first: HTMLElement | null = null;
  for (const b of boxes) {
    const slot = slots[b.page - 1];
    if (!slot) continue;
    const el = document.createElement("div");
    el.className = "synctex-highlight";
    const pad = 2;
    el.style.left = `${b.h * scale - pad}px`;
    el.style.top = `${(b.v - b.height) * scale - pad}px`;
    el.style.width = `${Math.max(b.width, 8) * scale + 2 * pad}px`;
    el.style.height = `${Math.max(b.height, 8) * scale + 2 * pad}px`;
    slot.el.appendChild(el);
    first ??= el;
  }
  if (scrollIntoView && first) {
    const sc = scroller.value!;
    const slotTop = (first.parentElement as HTMLElement).offsetTop;
    sc.scrollTo({ top: slotTop + first.offsetTop - sc.clientHeight / 3, behavior: "smooth" });
  }
}

function onDblClick(e: MouseEvent) {
  const pageEl = (e.target as HTMLElement).closest<HTMLElement>(".pdf-page");
  if (!pageEl) return;
  const rect = pageEl.getBoundingClientRect();
  const page = Number(pageEl.dataset.page);
  emit("inverse", page, (e.clientX - rect.left) / scale, (e.clientY - rect.top) / scale);
}

function onWheel(e: WheelEvent) {
  // Pinch-to-zoom on trackpads arrives as ctrl+wheel.
  if (!e.ctrlKey) return;
  e.preventDefault();
  const factor = Math.exp(-e.deltaY / 100);
  // Stretch the existing canvas immediately at 60fps, then re-render crisply once the pinch settles.
  setScale(scale * factor, scale * factor, true);
}

// ---------------------------------------------------------------------------
// Lifecycle
// ---------------------------------------------------------------------------

let resizeObserver: ResizeObserver | null = null;
let resizeTimer: ReturnType<typeof setTimeout> | undefined;

onMounted(() => {
  resizeObserver = new ResizeObserver(() => {
    if (typeof mode === "number") return scheduleRender();
    // A panel changes width as it moves, and its page follows at once.
    if (props.compact) {
      if (scroller.value?.clientWidth) setScale(scale, mode);
      return;
    }
    clearTimeout(resizeTimer);
    resizeTimer = setTimeout(() => setScale(scale, mode), 60);
  });
  resizeObserver.observe(scroller.value!);
  if (props.data) void load(props.data);
});

onBeforeUnmount(() => {
  clearTimeout(resizeTimer);
  clearTimeout(zoomRenderTimer);
  resizeObserver?.disconnect();
  loadToken++;
  renderQueue = [];
  slots.forEach(releasePage);
  void docTask?.destroy();
  doc = null;
  docTask = null;
});

watch(
  () => [props.data, props.version] as const,
  ([data]) => {
    if (data) void load(data);
  },
);
watch(
  () => props.highlightVersion,
  () => drawHighlights(true),
);
</script>

<template>
  <div
    ref="scroller"
    class="relative h-full overflow-auto bg-pdf"
    :class="{ 'fit-only': compact && !zoomed }"
    @scroll.passive="scheduleRender"
    @dblclick="onDblClick"
    @wheel="onWheel"
  >
    <div ref="pagesHost" class="flex w-max min-w-full flex-col items-center gap-3" :class="compact ? 'pb-16' : 'py-4'" />
    <div v-if="loading && !pageCount" class="absolute inset-0 flex items-center justify-center text-[13px]" :class="{ 'text-white/80': !compact }">
      Loading PDF…
    </div>
    <div v-if="loadError" class="absolute inset-x-4 top-4 rounded bg-danger px-3 py-2 text-[13px] text-white">
      Could not display the PDF: {{ loadError }}
    </div>
  </div>
</template>

<style scoped>
.fit-only { overflow-x:hidden; touch-action:pan-y; }
:deep(.pdf-page) {
  position: relative;
  flex-shrink: 0;
  background: #fff;
  box-shadow: 0 1px 4px rgba(0, 0, 0, 0.35);
}
:deep(.pdf-canvas) {
  position: absolute;
  inset: 0;
  width: 100% !important;
  height: 100% !important;
  display: block;
}
:deep(.pdf-find-highlight) {
  position: absolute;
  z-index: 2;
  pointer-events: none;
  background: rgb(255 210 0 / 0.35);
  mix-blend-mode: multiply;
}
:deep(.pdf-find-highlight.active) {
  background: rgb(255 130 0 / 0.55);
}
:deep(.textLayer) {
  user-select: text;
  -webkit-user-select: text;
}
</style>
