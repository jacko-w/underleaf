<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { compile, state, syncToCode, syncToPdf } from "../lib/store";
import { syncFromPdfView } from "../lib/pdfSync";
import { downloadPdf } from "../lib/actions";
import { desk, scene } from "../lib/desk";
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
const compact = useHost().kind === "panel";
const alone = computed(() => !desk.left || !desk.right);
const viewer = ref<InstanceType<typeof PdfViewerType>>();
const vs = ref<ViewerState>({ page: 1, numPages: 0, scale: 1, mode: "fit-width" });
const pageInput = ref("");

const zoomLabel = computed(() => `${Math.round(vs.value.scale * 100)}%`);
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
  <div ref="pane" tabindex="-1" class="pdf-pane flex min-w-0 flex-col outline-none" :class="compact ? 'absolute inset-[9px]' : 'relative h-full bg-pdf'">
    <header v-if="compact" aria-label="PDF controls" class="flex h-9 items-center gap-1 px-1 text-[12px]"
      :class="{ finding: state.ui.pdfFind }">
      <template v-if="state.pdfData && state.ui.pdfFind">
        <div class="pdf-find flex items-center gap-1">
          <input :ref="setFindField" v-model="query" data-pdf-find aria-label="Find in PDF" placeholder="Find"
            class="h-7 w-28 min-w-0 rounded-full bg-[var(--field)] px-3"
            @input="onQuery" @keydown.enter.prevent="onEnter" @keydown.esc.prevent.stop="closeFind" />
          <span aria-live="polite">{{ found.index }} of {{ found.total }}</span>
          <button class="pdf-btn" title="Close find" @click="closeFind"><Icon name="close" :size="16" /></button>
        </div>
      </template>
      <template v-else-if="state.pdfData">
        <button class="pdf-btn" title="Find in PDF" @click="state.ui.pdfFind = true"><Icon name="search" :size="18" /></button>
        <input id="pdf-page-input" v-model="pageInput" aria-label="PDF page"
          class="w-7 rounded text-center hover:bg-surface focus:bg-surface" @keydown.enter="submitPage" @blur="pageInput = String(vs.page)" />
        <span>/ {{ vs.numPages }}</span>
      </template>
      <Dropdown label="PDF actions" :width="188">
        <template #trigger="{ toggle, open }">
          <button class="pdf-btn" title="PDF actions" aria-haspopup="menu" :aria-expanded="open" @click="toggle"><Icon name="more_horiz" :size="18" /></button>
        </template>
        <MenuItem icon="play_arrow" :disabled="state.compiling" @select="compile()">Compile</MenuItem>
        <MenuItem icon="article" @select="state.ui.showLogs = !state.ui.showLogs">{{ state.ui.showLogs ? 'Hide' : 'Show' }} logs</MenuItem>
        <template v-if="state.pdfData">
          <template v-if="state.synctexAvailable">
            <MenuItem icon="my_location" @select="syncToPdf()">Show in PDF</MenuItem>
            <MenuItem icon="code" @select="syncFromPdfView()">Show in source</MenuItem>
          </template>
          <MenuItem icon="download" @select="downloadPdf()">Download PDF</MenuItem>
        </template>
      </Dropdown>
      <button v-if="alone" class="pdf-btn" :title="scene.cover ? 'Beside text' : 'Enlarge'" @click="desk.fit = scene.cover ? 'beside' : 'large'">
        <Icon :name="scene.cover ? 'code' : 'open_in_full'" :size="17" />
      </button>
    </header>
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

    <div class="relative min-h-0 flex-1">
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
      <div v-else class="absolute inset-0 flex flex-col items-center justify-center gap-3 text-center" :class="{ 'text-white/85': !compact }">
        <template v-if="state.compiling">
          <Icon name="progress_activity" class="spin" :size="36" />
          <p class="text-[14px]">Compiling your project…</p>
        </template>
        <template v-else>
          <Icon name="picture_as_pdf" :size="44" />
          <p class="text-[14px]">{{ compact ? "Compile to see your pages here" : "Click Recompile to see a preview of your document" }}</p>
          <Btn variant="primary" @click="compile()">{{ compact ? "Compile" : "Recompile" }}</Btn>
        </template>
      </div>

      <!-- Thin progress bar while recompiling over an existing PDF -->
      <div v-if="state.compiling && state.pdfData" class="absolute inset-x-0 top-0 h-0.5 overflow-hidden bg-accent/30">
        <div class="h-full w-1/3 animate-[progress_1.2s_ease-in-out_infinite] bg-accent" />
      </div>

      <LogsPane v-if="state.ui.showLogs" class="absolute inset-0 z-20" />
    </div>
  </div>
</template>

<style scoped>
@reference "../style.css";
/* The page occupies the whole panel, including the area under the controls. */
.pdf-pane header {
  position:absolute; z-index:10; top:10px; right:10px;
  border-radius:999px; color:var(--ink); background:var(--float); -webkit-backdrop-filter:blur(8px); backdrop-filter:blur(8px);
  box-shadow:inset 0 0 0 1px var(--float-edge), var(--float-shadow);
  font-variant-numeric:tabular-nums; white-space:nowrap;
}
.pdf-pane header .pdf-btn { border-radius:50%; }
@media (hover:hover) {
  .pdf-pane header { opacity:0; pointer-events:none; }
  .pdf-pane:hover header, .pdf-pane header:focus-within, .pdf-pane header:is(.finding, :has([aria-expanded=true])) { opacity:1; pointer-events:auto; }
}
@media (prefers-reduced-transparency: reduce) {
  .pdf-pane header { background:var(--popover); -webkit-backdrop-filter:none; backdrop-filter:none; }
}
@media (prefers-reduced-motion: no-preference) {
  .pdf-pane header { transition:opacity .14s ease; }
}
.pdf-pane header + div { border-radius:15px; overflow:hidden; }
.pdf-pane header + div :deep(.bg-pdf) { background:transparent; }
.pdf-pane header + div :deep(.pdf-page) { box-shadow:0 1px 3px #20342a14; border-radius:15px; overflow:hidden; }
.pdf-pane { container-type:inline-size; }
@container (max-width: 310px) {
  .pdf-pane > div > .pdf-btn[title="Zoom in"], .pdf-pane > div > .pdf-btn[title="Zoom out"] { display:none; }
}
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
