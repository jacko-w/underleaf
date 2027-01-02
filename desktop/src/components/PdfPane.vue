<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onBeforeUnmount, ref, watch, watchEffect } from "vue";
import { compile, state, syncToCode, syncToPdf } from "../lib/store";
import { syncFromPdfView } from "../lib/pdfSync";
import { downloadPdf } from "../lib/actions";
import { desk, frame, scene, setBack } from "../lib/desk";
import { useHost } from "../lib/host";
import Btn from "./Btn.vue";
import Dropdown from "./Dropdown.vue";
import Icon from "./Icon.vue";
import LogsPane from "./LogsPane.vue";
import MenuItem from "./MenuItem.vue";
import type PdfViewerType from "./PdfViewer.vue";
import type { ViewerState, ZoomMode } from "./PdfViewer.vue";

const PdfViewer = defineAsyncComponent(() => import("./PdfViewer.vue"));

/** In a panel the page fills the surface and its controls float over it. */
const host = useHost();
const compact = host.kind === "panel";
const alone = computed(() => !desk.left || !desk.right);
/** Too narrow for every control: the rest are in the menu. */
const narrow = computed(() => compact && (host.side === "left" ? frame.value.lw : frame.value.rw) < 380);
const viewer = ref<InstanceType<typeof PdfViewerType>>();
const vs = ref<ViewerState>({ page: 1, numPages: 0, scale: 1, mode: "fit-width" });
const pageInput = ref("");

const zoomLabel = computed(() => compact && vs.value.mode === "fit-width" ? "Fit" : `${Math.round(vs.value.scale * 100)}%`);
const presets: { label: string; mode: ZoomMode }[] = [
  { label: "Fit to width", mode: "fit-width" },
  { label: "Fit to page", mode: "fit-page" },
  { label: "50%", mode: 0.5 },
  { label: "75%", mode: 0.75 },
  { label: "100%", mode: 1 },
  { label: "150%", mode: 1.5 },
  { label: "200%", mode: 2 },
  { label: "400%", mode: 4 },
];

/** What to say about a PDF that isn't the current text's. */
const label = computed(() => {
  if (!state.pdfData && !state.result && !state.compileError) return;
  if (state.compiling) return;
  const logs = () => { state.ui.showLogs = true; };
  if (state.compileError || (state.result && !state.result.pdf_path)) {
    return { text: "Compile failed", title: state.pdfData ? "Showing the last PDF that built" : "Open the logs", act: logs, bad: true };
  }
  if (state.result && !state.result.success) return { text: "Has errors", title: "Built with errors. Open the logs", act: logs, bad: true };
  if (state.pdfData && state.pdfStale) return { text: "Out of date", title: "Edited since this PDF was built. Compile", act: () => void compile(), bad: false };
});

// Logs take the page's place. The page stays as it was underneath, for the way back.
const logs = computed(() => state.ui.showLogs);
const logsBack = computed(() => state.pdfData && vs.value.numPages ? `Page ${vs.value.page}` : "PDF");
function closeLogs() {
  state.ui.showLogs = state.ui.showRawLog = false;
  void nextTick(() => pane.value?.focus({ preventScroll: true }));
}
watchEffect(onCleanup => {
  if (compact && logs.value && !state.ui.showRawLog) onCleanup(setBack("pdf", closeLogs));
});

const pane = ref<HTMLDivElement>();
const findField = ref<HTMLInputElement | null>(null);
const query = ref("");
const found = ref({ index: 0, total: 0 });
let searched = "";
let findTimer: ReturnType<typeof setTimeout> | undefined;

function runFind() {
  clearTimeout(findTimer);
  searched = query.value;
  viewer.value?.find(searched);
}
function onQuery() {
  clearTimeout(findTimer);
  findTimer = setTimeout(runFind, 150);
}
function onEnter(e: KeyboardEvent) {
  if (query.value !== searched) runFind();
  else viewer.value?.findNext(e.shiftKey ? -1 : 1);
}
function closeFind() {
  state.ui.pdfFind = false;
  pane.value?.focus({ preventScroll: true });
}
const setFindField = (el: unknown) => (findField.value = el as HTMLInputElement | null);
watch(
  () => state.ui.pdfFind,
  async (open) => {
    if (open) {
      state.ui.showLogs = false;
      await nextTick();
      findField.value?.select();
      return;
    }
    clearTimeout(findTimer);
    query.value = searched = "";
    viewer.value?.clearFind();
  },
  { immediate: true },
);
onBeforeUnmount(() => clearTimeout(findTimer));

function onState(s: ViewerState) {
  vs.value = s;
  if (document.activeElement?.id !== "pdf-page-input") pageInput.value = String(s.page);
}
function submitPage() {
  const n = parseInt(pageInput.value, 10);
  if (!Number.isNaN(n)) viewer.value?.gotoPage(n);
}
</script>

<template>
  <div class="contents">
    <div ref="pane" tabindex="-1" class="pdf-pane flex min-w-0 flex-col outline-none"
      :class="[compact ? 'absolute inset-[9px]' : 'relative h-full bg-pdf', compact && logs && 'invisible']">
      <div v-if="compact" role="toolbar" aria-label="PDF controls" class="tools" :class="{ finding: state.ui.pdfFind }">
        <template v-if="state.pdfData && state.ui.pdfFind">
          <div class="pdf-find flex items-center gap-1">
            <input :ref="setFindField" v-model="query" data-pdf-find aria-label="Find in PDF" placeholder="Find"
              class="h-7 w-28 min-w-0 rounded-full bg-[var(--field)] px-3"
              @input="onQuery" @keydown.enter.prevent="onEnter" @keydown.esc.prevent.stop="closeFind" />
            <span aria-live="polite">{{ found.index }} of {{ found.total }}</span>
            <button class="pdf-btn" title="Close find" @click="closeFind"><Icon name="close" :size="16" /></button>
          </div>
        </template>
        <template v-else>
          <template v-if="state.pdfData">
            <button class="pdf-btn" title="Find in PDF" @click="state.ui.pdfFind = true"><Icon name="search" :size="18" /></button>
            <input id="pdf-page-input" v-model="pageInput" aria-label="PDF page"
              class="w-7 rounded text-center hover:bg-surface focus:bg-surface" @keydown.enter="submitPage" @blur="pageInput = String(vs.page)" />
            <span class="mr-1">/ {{ vs.numPages }}</span>
            <button v-if="!narrow" class="pdf-btn" title="Zoom out" @click="viewer?.zoomOut()"><Icon name="remove" :size="18" /></button>
            <Dropdown label="Zoom" :width="170">
              <template #trigger="{ toggle, open }">
                <button class="zoom" title="Zoom" aria-haspopup="menu" :aria-expanded="open" @click="toggle">{{ zoomLabel }}</button>
              </template>
              <template v-if="narrow">
                <MenuItem icon="zoom_in" @select="viewer?.zoomIn()">Zoom in</MenuItem>
                <MenuItem icon="zoom_out" @select="viewer?.zoomOut()">Zoom out</MenuItem>
                <div class="menu-gap" />
              </template>
              <MenuItem v-for="p in presets" :key="p.label" :checked="vs.mode === p.mode" @select="viewer?.setZoom(p.mode)">{{ p.label }}</MenuItem>
            </Dropdown>
            <button v-if="!narrow" class="pdf-btn" title="Zoom in" @click="viewer?.zoomIn()"><Icon name="add" :size="18" /></button>
            <template v-if="!narrow">
              <button class="pdf-btn" title="Download PDF" @click="downloadPdf()"><Icon name="download" :size="18" /></button>
              <button class="pdf-btn" title="Logs" @click="state.ui.showLogs = true"><Icon name="article" :size="18" /></button>
            </template>
          </template>
          <Dropdown label="PDF actions" :width="188">
            <template #trigger="{ toggle, open }">
              <button class="pdf-btn" title="PDF actions" aria-haspopup="menu" :aria-expanded="open" @click="toggle"><Icon name="more_horiz" :size="18" /></button>
            </template>
            <MenuItem icon="play_arrow" :disabled="state.compiling" @select="compile()">Compile</MenuItem>
            <MenuItem v-if="narrow || !state.pdfData" icon="article" @select="state.ui.showLogs = true">Logs</MenuItem>
            <template v-if="state.pdfData">
              <template v-if="state.synctexAvailable">
                <MenuItem icon="my_location" @select="syncToPdf()">Show in PDF</MenuItem>
                <MenuItem icon="code" @select="syncFromPdfView()">Show in source</MenuItem>
              </template>
              <MenuItem v-if="narrow" icon="download" @select="downloadPdf()">Download PDF</MenuItem>
            </template>
          </Dropdown>
        </template>
        <button v-if="alone" class="pdf-btn" :title="scene.cover ? 'Beside text' : 'Enlarge'" @click="desk.fit = scene.cover ? 'beside' : 'large'">
          <Icon :name="scene.cover ? 'code' : 'open_in_full'" :size="17" />
        </button>
      </div>
      <div v-else class="flex h-9 shrink-0 items-center gap-1 border-b border-divider bg-toolbar px-2 text-toolbar-fg">
        <div v-if="state.pdfData && state.ui.pdfFind" class="pdf-find flex min-w-0 flex-1 items-center gap-1 text-[12px]">
          <input :ref="setFindField" v-model="query" data-pdf-find aria-label="Find in PDF" placeholder="Find in PDF"
            class="h-6 min-w-0 flex-1 rounded border border-surface-border bg-surface px-1.5 text-surface-fg outline-none focus:border-accent"
            @input="onQuery" @keydown.enter.prevent="onEnter" @keydown.esc.prevent.stop="closeFind" />
          <span class="shrink-0" aria-live="polite">{{ found.index }} of {{ found.total }}</span>
          <button class="pdf-btn" title="Close find" @click="closeFind"><Icon name="close" :size="16" /></button>
        </div>
        <template v-else-if="state.pdfData">
          <button class="pdf-btn" title="Previous page" :disabled="vs.page <= 1" @click="viewer?.gotoPage(vs.page - 1)">
            <Icon name="keyboard_arrow_up" />
          </button>
          <button class="pdf-btn" title="Next page" :disabled="vs.page >= vs.numPages" @click="viewer?.gotoPage(vs.page + 1)">
            <Icon name="keyboard_arrow_down" />
          </button>
          <input
            id="pdf-page-input"
            v-model="pageInput"
            class="h-6 w-9 rounded border border-surface-border bg-surface text-center text-[12px] text-surface-fg outline-none focus:border-accent"
            @keydown.enter="submitPage"
            @blur="pageInput = String(vs.page)"
          />
          <span class="text-[12px] opacity-70">/ {{ vs.numPages }}</span>
        </template>
        <span v-else class="pl-1 text-[12.5px] opacity-70">PDF preview</span>

        <div v-if="!state.ui.pdfFind" class="flex-1" />

        <template v-if="state.pdfData && !state.ui.pdfFind">
          <button class="pdf-btn" title="Find in PDF" @click="state.ui.pdfFind = true"><Icon name="search" /></button>
          <button class="pdf-btn" title="Zoom out" @click="viewer?.zoomOut()"><Icon name="remove" /></button>
          <Dropdown label="Zoom" :width="160">
            <template #trigger="{ toggle }">
              <button class="flex h-7 items-center gap-0.5 rounded px-2 text-[12.5px] hover:bg-header-hover" @click="toggle">
                {{ zoomLabel }} <Icon name="expand_more" :size="16" />
              </button>
            </template>
            <MenuItem icon="zoom_in" @select="viewer?.zoomIn()">Zoom in</MenuItem>
            <MenuItem icon="zoom_out" @select="viewer?.zoomOut()">Zoom out</MenuItem>
            <div class="menu-gap" />
            <MenuItem v-for="p in presets" :key="p.label" :checked="vs.mode === p.mode" @select="viewer?.setZoom(p.mode)">
              {{ p.label }}
            </MenuItem>
          </Dropdown>
          <button class="pdf-btn" title="Zoom in" @click="viewer?.zoomIn()"><Icon name="add" /></button>
          <div class="mx-1 h-5 border-l border-surface-border" />
          <button class="pdf-btn" title="Download PDF" @click="downloadPdf()"><Icon name="download" /></button>
        </template>
      </div>

      <div class="page relative min-h-0 flex-1">
        <PdfViewer
          v-if="state.pdfData"
          ref="viewer"
          :compact="compact"
          :data="state.pdfData"
          :version="state.pdfVersion"
          :highlights="state.highlights"
          :highlight-version="state.highlightVersion"
          class="absolute inset-0"
          @state="onState"
          @inverse="syncToCode"
          @found="(index, total) => (found = { index, total })"
        />
        <div v-else class="absolute inset-0 flex flex-col items-center justify-center gap-3 text-center text-[14px]">
          <p role="status">{{ state.compiling ? "Compiling…" : "Compile to see your pages." }}</p>
          <Btn v-if="!state.compiling" variant="primary" @click="compile()">Compile</Btn>
        </div>

        <!-- Thin progress bar while recompiling over an existing PDF -->
        <div v-if="state.compiling && state.pdfData" class="absolute inset-x-0 top-0 h-0.5 overflow-hidden bg-accent/30">
          <div class="h-full w-1/3 animate-[progress_1.2s_ease-in-out_infinite] bg-accent" />
        </div>

        <LogsPane v-if="logs && !compact" :back="logsBack" class="absolute inset-0 z-20 bg-surface text-surface-fg" @close="closeLogs" />
      </div>
      <!-- Quiet, and clear of the corner button beside it. -->
      <button v-if="compact && label" class="label" :class="[host.side, { bad: label.bad }]" :title="label.title" @click="label.act">
        {{ label.text }}
      </button>
    </div>
    <LogsPane v-if="logs && compact" :back="logsBack" @close="closeLogs" />
  </div>
</template>

<style scoped>
@reference "../style.css";
/* The page occupies the whole panel, including the area under the controls. */
.tools, .label {
  position:absolute; z-index:10; color:var(--ink); background:var(--float);
  -webkit-backdrop-filter:blur(8px); backdrop-filter:blur(8px);
  box-shadow:inset 0 0 0 1px var(--float-edge), var(--float-shadow);
}
.tools {
  top:10px; right:10px; display:flex; height:36px; align-items:center; gap:2px; padding:0 4px; border-radius:999px;
  font-size:12px; font-variant-numeric:tabular-nums; white-space:nowrap;
}
.tools .pdf-btn { border-radius:50%; }
.zoom { height:28px; min-width:36px; padding:0 6px; border-radius:14px; }
.zoom:hover, .zoom[aria-expanded=true] { background:var(--hover); }
.label { bottom:18px; left:12px; height:30px; padding:0 12px; border-radius:15px; font-size:12px; font-weight:550; white-space:nowrap; }
.label.bad { color:var(--bad); }
.label:hover { background:var(--popover); }
/* The theme switch has this corner of a left panel. */
.label.left { left:62px; }
@media (hover:hover) {
  .tools { opacity:0; pointer-events:none; }
  .pdf-pane:hover .tools, .tools:focus-within, .tools:is(.finding, :has([aria-expanded=true])) { opacity:1; pointer-events:auto; }
}
@media (prefers-reduced-transparency: reduce) {
  .tools, .label { background:var(--popover); -webkit-backdrop-filter:none; backdrop-filter:none; }
}
@media (prefers-reduced-motion: no-preference) {
  .tools { transition:opacity .14s ease; }
}
.tools + .page { border-radius:15px; overflow:hidden; }
.tools + .page :deep(.bg-pdf) { background:transparent; }
.tools + .page :deep(.pdf-page) { box-shadow:0 1px 3px #20342a14; border-radius:15px; overflow:hidden; }
.pdf-btn {
  @apply flex h-7 w-7 items-center justify-center rounded hover:bg-header-hover disabled:opacity-35 disabled:hover:bg-transparent;
}
@keyframes progress {
  from {
    transform: translateX(-100%);
  }
  to {
    transform: translateX(300%);
  }
}
</style>
