<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { closeProject, compile, importFiles, renameProject, state, syncToPdf } from "../lib/store";
import { useWordCount, wordCountSummary } from "../lib/wordCount";
import { syncFromPdfView } from "../lib/pdfSync";
import { readStored, writeStored } from "../lib/storage";
import { revealProject } from "../lib/actions";
import { incognitoLabel } from "../lib/incognito";
import Dropdown from "./Dropdown.vue";
import MenuItem from "./MenuItem.vue";
import PromptModal from "./PromptModal.vue";
import ImagePreview from "./ImagePreview.vue";
import { imagePreview } from "../lib/imagePreview";
import LayerDesk from "./LayerDesk.vue";
import EditorPane from "./EditorPane.vue";
import HeaderBar from "./HeaderBar.vue";
import Icon from "./Icon.vue";
import PdfPane from "./PdfPane.vue";
import ResearchPanel from "./ResearchPanel.vue";
import ResizeHandle from "./ResizeHandle.vue";
import ReviewPanel from "./ReviewPanel.vue";
import Sidebar from "./Sidebar.vue";

// In the classic layout Research and Review share the left slot; the one opened last shows.
watch(() => state.ui.showReview, open => { if (open && !state.ui.layers) state.ui.researchOpen = false; });
watch(() => state.ui.researchOpen, open => { if (open && !state.ui.layers) state.ui.showReview = false; });

const renaming = ref(false);
const historyOpen = ref(false);
const paper = ref({ left: "0px", width: "100%" });
const layers = computed(() => state.ui.layers && state.ui.layout !== "pdf");
const wordCount = useWordCount();
const status = computed(() => ({
  error: "Save failed",
  unsaved: "Unsaved changes",
  saving: "Saving…",
  saved: "Saved locally",
})[state.saveState]);

function position(left: number, width: number) {
  paper.value = { left: left + "px", width: width + "px" };
}
function switchWorkspace() {
  state.ui.layers = !state.ui.layers;
  state.ui.showOutline = !state.ui.layers;
  writeStored("layerMode", String(state.ui.layers));
  state.ui.layout = state.ui.layers ? "editor" : "split";
  state.ui.sidebarCollapsed = state.ui.layers;
  state.ui.showReview = false;
  state.ui.researchOpen = false;
  state.ui.showLogs = false;
}
if (state.ui.layers) {
  state.ui.showOutline = false;
  state.ui.sidebarCollapsed = true;
  state.ui.layout = "editor";
}

// Panel sizes, remembered across sessions.
function stored(key: string, fallback: number) {
  const v = Number(readStored(key));
  return v > 0 ? v : fallback;
}
const sidebarWidth = ref(stored("sidebarWidth", 240));
const pdfRatio = ref(stored("pdfRatio", 0.5));
const splitArea = ref<HTMLDivElement>();

function saveLayoutSizes() {
  try {
    writeStored("sidebarWidth", String(sidebarWidth.value));
    writeStored("pdfRatio", String(pdfRatio.value));
  } catch {
    /* ignore */
  }
}

function dragSidebar(dx: number) {
  state.ui.sidebarCollapsed = false;
  sidebarWidth.value = Math.min(520, Math.max(160, sidebarWidth.value + dx));
}
function dragSplit(dx: number) {
  const w = splitArea.value?.clientWidth ?? 1;
  pdfRatio.value = Math.min(0.8, Math.max(0.2, pdfRatio.value - dx / w));
}

const showEditor = computed(() => state.ui.layout !== "pdf");
const showPdf = computed(() => state.ui.layout !== "editor");
const canSync = computed(() => state.synctexAvailable && !!state.pdfData);

// Global shortcuts (also when the focus is in the PDF or the file tree).
function onKey(e: KeyboardEvent) {
  const mod = e.metaKey || e.ctrlKey;
  if (mod && e.shiftKey && e.key.toLowerCase() === "s" && state.info?.overleafName) {
    e.preventDefault();
    if (!document.querySelector('[role="dialog"]')) state.ui.syncOpen = true;
  } else if (mod && e.key === "Enter") {
    e.preventDefault();
    void compile();
  } else if (mod && e.key.toLowerCase() === "s") {
    e.preventDefault();
    void compile();
  }
}

// Files dragged in from Finder/Explorer are uploaded into the selected folder.
const dropping = ref(false);
let unlistenDrop: UnlistenFn | null = null;
onMounted(async () => {
  window.addEventListener("keydown", onKey);
  unlistenDrop = await getCurrentWebview().onDragDropEvent((event) => {
    const p = event.payload;
    if (p.type === "enter" || p.type === "over") dropping.value = true;
    else if (p.type === "leave") dropping.value = false;
    else if (p.type === "drop") {
      dropping.value = false;
      if (p.paths.length) void importFiles(p.paths);
    }
  });
});
onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKey);
  unlistenDrop?.();
});

</script>

<template>
  <div class="flex h-full flex-col">
    <HeaderBar v-show="!layers" v-model:history-open="historyOpen" @workspace="switchWorkspace" />

    <div class="relative flex min-h-0 flex-1" :class="{ 'layers-workspace': layers }">
      <ResearchPanel v-if="!layers && state.ui.researchOpen" :key="state.info?.root" @close="state.ui.researchOpen = false" />
      <ReviewPanel
        v-else-if="!layers && state.ui.showReview && state.info?.overleafName"
        :key="state.info.root"
        @close="state.ui.showReview = false"
      />
      <template v-else-if="!layers && !state.ui.sidebarCollapsed">
        <Sidebar :style="{ width: `${sidebarWidth}px` }" class="shrink-0" />
        <ResizeHandle title="Drag to resize, double-click to hide" @drag="dragSidebar" @drag-end="saveLayoutSizes" @toggle="state.ui.sidebarCollapsed = true" />
      </template>
      <!-- Collapsed sidebar: a slim strip with the arrow to bring it back -->
      <div v-else-if="!layers" class="flex w-9 shrink-0 flex-col items-center border-r border-divider bg-sidebar text-sidebar-fg">
        <button
          class="mt-1 flex h-7 w-7 items-center justify-center rounded hover:bg-sidebar-hover"
          title="Show sidebar (⌥⌘B)"
          @click="state.ui.sidebarCollapsed = false"
        >
          <Icon name="keyboard_double_arrow_right" :size="19" />
        </button>
      </div>

      <div ref="splitArea" class="flex min-w-0 flex-1">
        <!-- C. Editor -->
        <section v-show="showEditor" class="min-w-0 flex-1" :class="{ manuscript: layers }" :style="layers ? paper : undefined">
          <EditorPane :minimal="layers" />
        </section>

        <!-- SyncTeX arrows live on the divider, as in Overleaf -->
        <ResizeHandle v-if="!layers && showEditor && showPdf" class="w-[14px]!" @drag="dragSplit" @drag-end="saveLayoutSizes">
          <div class="flex flex-col gap-1.5">
            <button
              class="sync-btn"
              :disabled="!canSync"
              title="Go to code location in PDF (→)"
              @click="syncToPdf()"
            >
              <Icon name="arrow_forward" :size="14" />
            </button>
            <button
              class="sync-btn"
              :disabled="!canSync"
              title="Go to PDF location in code (←). Tip: double-click the PDF"
              @click="syncFromPdfView()"
            >
              <Icon name="arrow_back" :size="14" />
            </button>
          </div>
        </ResizeHandle>

        <!-- D. PDF -->
        <section
          v-if="!layers"
          v-show="showPdf"
          class="min-w-0"
          :style="showEditor ? { flex: `0 0 ${pdfRatio * 100}%` } : { flex: '1 1 0' }"
        >
          <PdfPane />
        </section>
      </div>

      <ImagePreview v-if="imagePreview" />
      <LayerDesk v-if="layers" @position="position" />
      <button
        v-if="layers && wordCount"
        class="word-pill"
        :title="wordCountSummary(wordCount) + ' — click for breakdown'"
        aria-label="Word count"
        @click="state.ui.wordCountOpen = !state.ui.wordCountOpen"
      >
        {{ wordCount.words.toLocaleString() }} {{ wordCount.words === 1 ? "word" : "words" }}
      </button>
      <header v-if="layers" class="manuscript-row" :style="paper">
        <Dropdown class="min-w-0" width="14rem">
          <template #trigger="{ toggle }">
            <button class="flex max-w-full items-center gap-2" title="Project menu" @click="toggle">
              <Icon name="eco" :size="17" class="text-accent" />
              <span class="truncate">{{ state.displayName }}</span>
              <span v-if="state.openPath" class="opacity-50">/</span>
              <span class="truncate font-medium">{{ state.openPath }}</span>
              <Icon name="expand_more" :size="15" />
            </button>
          </template>
          <MenuItem icon="home" @select="closeProject()">All projects</MenuItem>
          <MenuItem icon="edit" @select="renaming = true">Rename project</MenuItem>
          <MenuItem icon="folder_open" @select="revealProject()">Show in Finder</MenuItem>
          <MenuItem icon="history" @select="historyOpen = true">Version history</MenuItem>
          <MenuItem icon="download" @select="state.ui.exportOpen = true">Export to Markdown…</MenuItem>
          <MenuItem icon="spellcheck" @select="state.ui.grammarOpen = true">Check grammar…</MenuItem>
          <MenuItem icon="fact_check" @select="state.ui.verifyOpen = true">Build/Verify paper…</MenuItem>
          <MenuItem icon="neurology" @select="state.ui.researchOpen = true">Research with Claude</MenuItem>
          <MenuItem v-if="state.info?.overleafName" icon="sync" @select="state.ui.syncOpen = true">Sync with Overleaf</MenuItem>
          <MenuItem v-if="state.info?.overleafName" icon="visibility_off" @select="state.ui.incognitoOpen = true">Edit incognito…</MenuItem>
          <div class="my-1 border-t border-surface-border" />
          <MenuItem icon="build" @select="state.ui.settingsTab = 'compiler'; state.ui.settingsOpen = true">Compiler settings</MenuItem>
          <MenuItem icon="settings" @select="state.ui.settingsTab = 'index'; state.ui.settingsOpen = true">Settings</MenuItem>
          <MenuItem icon="view_column" @select="switchWorkspace">Classic layout</MenuItem>
        </Dropdown>
        <PromptModal v-if="renaming" title="Rename project" label="Project name" :initial="state.displayName"
          confirm-label="Rename" @close="renaming = false" @confirm="renaming = false; renameProject($event)" />
        <button v-if="state.incognito" class="shrink-0 rounded-full bg-toolbar px-3 py-1 text-[12px] font-semibold"
          title="Edit incognito" @click="state.ui.incognitoOpen = true">{{ incognitoLabel(state.incognito) }}</button>
        <span class="flex-1" />
        <span v-if="state.saveState !== 'saved'" role="status" :class="{ 'text-danger': state.saveState === 'error' }">{{ status }}</span>
        <div v-if="state.openPath?.endsWith('.tex')" class="flex rounded-xl bg-toolbar p-0.5">
          <button v-for="mode in ['Code', 'Visual']" :key="mode" class="mode"
            :aria-pressed="state.ui.visual === (mode === 'Visual')" @click="state.ui.visual = mode === 'Visual'">{{ mode }}</button>
        </div>
        <button class="grid h-8 w-8 shrink-0 place-items-center rounded-full text-accent hover:bg-toolbar"
          title="Compile (⌘Enter)" :disabled="state.compiling" @click="compile()">
          <Icon :name="state.compiling ? 'progress_activity' : 'play_arrow'" :class="{ 'animate-spin': state.compiling }" />
        </button>
      </header>
      <div
        v-if="dropping"
        class="pointer-events-none absolute inset-2 z-40 flex items-center justify-center rounded-lg border-2 border-dashed border-accent bg-accent/15 text-[15px] font-semibold text-white"
      >
        <span class="rounded-full bg-accent px-4 py-2">Drop files to upload them to {{ state.selectedPath ? "the selected folder" : "the project" }}</span>
      </div>
    </div>

  </div>
</template>

<style scoped>
@reference "../style.css";
.layers-workspace {
  background:var(--app-bg); color:var(--surface-fg);
  font-family:Inter, -apple-system, sans-serif;
}
.layers-workspace :deep(.layer .text-accent) { color:var(--action-ink); }
.layers-workspace.native-glass { background:transparent; }
.manuscript-row {
  position:absolute; top:24px; display:flex; align-items:center; gap:10px;
  padding:0 24px 0 46px; font-size:13px; color:var(--toolbar-fg); transition:left .28s ease;
}
.mode { padding:4px 11px; font-size:12px; border-radius:9px; }
.mode[aria-pressed=true] { background:var(--surface); box-shadow:0 1px 3px #20342620; }
.manuscript { position:absolute; top:84px; bottom:58px; transition:left .28s ease; }
.word-pill {
  position:absolute; left:82px; bottom:34px; z-index:31;
  height:40px; padding:0 13px; border-radius:20px;
  font-size:12.5px; font-variant-numeric:tabular-nums; color:var(--toolbar-fg);
  background:color-mix(in srgb, var(--surface) 78%, transparent);
  -webkit-backdrop-filter:blur(8px); backdrop-filter:blur(8px);
  box-shadow:var(--glass-rim);
  display:inline-flex; align-items:center;
}
.word-pill:hover { color:var(--action-ink); background:color-mix(in srgb, var(--surface) 92%, transparent); }

@media (prefers-reduced-motion: reduce) { .manuscript, .manuscript-row { transition:none; } }
.sync-btn {
  @apply flex h-6 w-[12px] items-center justify-center rounded-sm bg-accent text-white shadow hover:bg-accent-hover disabled:bg-surface-muted disabled:opacity-60;
}
</style>
