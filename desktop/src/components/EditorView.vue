<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { available, desk, frame, isOpen, openTool, place, setLayers, setPlace, toggleTool } from "../lib/desk";
import { paperWidth, toolIds, tools } from "../lib/layers";
import { ipc } from "../lib/ipc";
import { closeProject, compile, importFiles, notify, renameProject, state, syncToPdf } from "../lib/store";
import { useWordCount, wordCountSummary } from "../lib/wordCount";
import { syncFromPdfView } from "../lib/pdfSync";
import { readStored, writeStored } from "../lib/storage";
import { revealProject } from "../lib/actions";
import { incognitoLabel } from "../lib/incognito";
import { windowControls } from "../lib/windowControls";
import Dropdown from "./Dropdown.vue";
import MenuItem from "./MenuItem.vue";
import EditorPane from "./EditorPane.vue";
import GrammarStatus from "./GrammarStatus.vue";
import HeaderBar from "./HeaderBar.vue";
import Icon from "./Icon.vue";
import ResizeHandle from "./ResizeHandle.vue";
import ToolHost from "./ToolHost.vue";

const layers = computed(() => state.ui.layers);
const wordCount = useWordCount();
const status = computed(() => ({
  error: "Save failed",
  unsaved: "Unsaved changes",
  saving: "Saving…",
  saved: "Saved locally",
})[state.saveState]);
/** A scheduled sync that could not run. */
const needsYou = computed(() => state.incognito?.state === "blocked" || state.incognito?.state === "overdue");
const failed = computed(() => !state.compiling && !!(state.compileError || (state.result && !state.result.pdf_path)));

/** The page slides between its panels and never changes its width, so the text never re-wraps. */
const paper = computed(() => ({
  left: frame.value.start + "px",
  width: paperWidth(desk.width) + "px",
  opacity: frame.value.paper,
  visibility: frame.value.paper ? undefined : "hidden" as const,
}));
/** Keeps the title clear of the window buttons when the page is pushed to the edge. */
const titleInset = computed(() => windowControls.value ? Math.max(0, 100 - frame.value.start) + "px" : 0);
const fileName = computed(() => state.openPath?.split("/").pop());

/** Tools without a circle are still a click away here. */
const unpinned = computed(() => toolIds.filter(id => available(id) && !tools[id].fixed && !tools[id].view && id !== "words"
  && !desk.prefs.left.includes(id) && !desk.prefs.right.includes(id)));

const renaming = ref(false);
const nameField = ref<HTMLInputElement>();
async function startRenaming() {
  renaming.value = true;
  await nextTick();
  nameField.value?.select();
}
function rename(save: boolean) {
  if (!renaming.value) return;
  const name = nameField.value?.value ?? "";
  renaming.value = false;
  if (save) void renameProject(name);
  void nextTick(() => place("title")?.focus());
}

// A local copy of the project every few minutes, unless its history is being looked at.
let backupTimer: ReturnType<typeof setTimeout> | undefined;
async function backup() {
  try {
    if (!isOpen("history")) await ipc.backups(true);
  } catch {
    notify("Local backup failed. Open Version history to retry.", "error");
  }
  backupTimer = setTimeout(backup, 5 * 60_000);
}
// Let initial project open and compilation finish before hashing the project tree.
onMounted(() => { backupTimer = setTimeout(backup, 4_000); });
onBeforeUnmount(() => clearTimeout(backupTimer));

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
    openTool("sync");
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
    <HeaderBar v-if="!layers" />

    <div class="relative flex min-h-0 flex-1" :class="{ 'layers-workspace': layers }">
      <template v-if="!layers">
        <ToolHost v-if="isOpen('ask')" id="ask" :key="'ask' + state.info?.root" kind="column" class="classic-column" />
        <ToolHost v-else-if="state.ui.showReview && state.info?.overleafName" id="review" :key="'review' + state.info.root" kind="column" class="classic-column" />
        <template v-else-if="!state.ui.sidebarCollapsed">
          <ToolHost id="files" kind="column" :style="{ width: `${sidebarWidth}px` }" class="shrink-0" />
          <ResizeHandle title="Drag to resize, double-click to hide" @drag="dragSidebar" @drag-end="saveLayoutSizes" @toggle="state.ui.sidebarCollapsed = true" />
        </template>
        <!-- Collapsed sidebar: a slim strip with the arrow to bring it back -->
        <div v-else class="flex w-9 shrink-0 flex-col items-center border-r border-divider bg-sidebar text-sidebar-fg">
          <button
            class="mt-1 flex h-7 w-7 items-center justify-center rounded hover:bg-sidebar-hover"
            title="Show sidebar (⌥⌘B)"
            @click="state.ui.sidebarCollapsed = false"
          >
            <Icon name="keyboard_double_arrow_right" :size="19" />
          </button>
        </div>
      </template>
      <div v-else class="absolute inset-x-0 top-0 h-[70px]" data-tauri-drag-region />

      <div ref="splitArea" class="flex min-w-0 flex-1" :class="{ contents: layers }">
        <!-- C. Editor -->
        <section v-show="layers || showEditor" class="min-w-0 flex-1" :class="{ manuscript: layers }"
          :style="layers ? paper : undefined" :inert="layers && !frame.paper">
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
          <ToolHost id="pdf" kind="column" />
        </section>
      </div>

      <template v-if="layers">
        <header class="title-row" :style="{ ...paper, paddingLeft: titleInset }" :inert="!frame.paper" data-tauri-drag-region>
          <input v-if="renaming" ref="nameField" :value="state.displayName" aria-label="Project name" class="name-field"
            spellcheck="false" autocomplete="off" @keydown.enter.prevent="rename(true)" @keydown.esc.stop.prevent="rename(false)" @blur="rename(true)" />
          <Dropdown v-else class="-ml-1 min-w-0" label="Project menu">
            <template #trigger="{ toggle, open }">
              <button :ref="setPlace('title')" class="project" title="Project menu" aria-haspopup="menu" :aria-expanded="open" @click="toggle">
                <Icon name="eco" :size="18" class="text-accent" />
                <span class="project-name truncate">{{ state.displayName }}</span>
                <span v-if="fileName" class="project-name text-surface-muted">/</span>
                <strong v-if="fileName" class="truncate" :title="state.openPath ?? undefined">{{ fileName }}</strong>
                <Icon name="expand_more" :size="15" />
              </button>
            </template>
            <MenuItem icon="home" @select="closeProject()">All projects</MenuItem>
            <MenuItem icon="edit" @select="startRenaming">Rename project</MenuItem>
            <MenuItem icon="folder_open" @select="revealProject()">Show in Finder</MenuItem>
            <div v-if="unpinned.length" class="menu-gap" />
            <MenuItem v-for="id in unpinned" :key="id" :icon="tools[id].icon" @select="openTool(id)">{{ tools[id].label }}</MenuItem>
            <div class="menu-gap" />
            <MenuItem icon="add" :disabled="state.openKind !== 'text'" @select="openTool(desk.insert)">Insert…</MenuItem>
            <MenuItem icon="format_list_numbered" @select="openTool('words')">Word count</MenuItem>
            <div class="menu-gap" />
            <MenuItem icon="view_column" @select="setLayers(false)">Classic layout</MenuItem>
          </Dropdown>
          <button v-if="state.incognito" :ref="setPlace('incognito')" class="local-only" :class="{ due: needsYou }"
            :title="incognitoLabel(state.incognito)" :aria-label="needsYou ? `Local only. ${incognitoLabel(state.incognito)}` : undefined"
            @click="openTool('incognito', { anchor: () => place('incognito') })">Local only</button>
          <span class="flex-1" data-tauri-drag-region />
          <div v-if="state.openPath?.endsWith('.tex')" class="modes">
            <button v-for="mode in ['Code', 'Visual']" :key="mode" class="mode"
              :aria-pressed="state.ui.visual === (mode === 'Visual')" @click="state.ui.visual = mode === 'Visual'">{{ mode }}</button>
          </div>
          <button class="compile" title="Compile (⌘Enter)" aria-label="Compile" :disabled="state.compiling" @click="compile()">
            <Icon :name="state.compiling ? 'progress_activity' : 'play_arrow'" :size="21" :class="{ spin: state.compiling }" />
          </button>
        </header>
        <footer class="foot" :style="paper" :inert="!frame.paper">
          <template v-if="wordCount">
            <button :ref="setPlace('words')" :title="wordCountSummary(wordCount)" aria-label="Word count" :aria-expanded="isOpen('words')"
              @click="toggleTool('words', { anchor: () => place('words') })">
              {{ wordCount.words.toLocaleString() }} {{ wordCount.words === 1 ? "word" : "words" }}
            </button>
            ·
          </template>
          <span role="status" :class="{ 'text-danger': state.saveState === 'error' }">{{ status }}</span>
          <template v-if="failed">
            ·
            <button class="text-danger" @click="state.ui.showLogs = true; openTool('pdf')">Compile failed</button>
          </template>
          <GrammarStatus />
        </footer>
      </template>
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
.layers-workspace { background:var(--app-bg); color:var(--ink); font-family:Inter, -apple-system, sans-serif; }
.native-glass .layers-workspace { background:transparent; }
.title-row {
  position:absolute; top:0; height:70px; display:flex; align-items:center; gap:6px; font-size:13px; background:var(--app-bg);
}
.project { display:flex; max-width:100%; height:32px; align-items:center; gap:9px; padding:0 8px; border-radius:16px; }
.project:hover, .project[aria-expanded=true] { background:var(--hover); }
.project strong { font-weight:600; }
.name-field {
  width:16rem; height:32px; margin-left:-4px; padding:0 12px; border-radius:16px; background:var(--field);
  outline:2px solid var(--focus); outline-offset:-2px;
}
.local-only { flex:none; height:28px; padding:0 11px; border-radius:14px; font-size:12px; font-weight:550; color:var(--action-ink); background:var(--selected); }
.local-only.due:before { content:""; display:inline-block; width:7px; height:7px; margin-right:6px; border-radius:50%; background:var(--mark-edge); }
.modes { display:flex; flex:none; padding:2px; border-radius:16px; background:var(--hover); }
.mode { padding:4px 11px; font-size:12px; border-radius:14px; }
.mode[aria-pressed=true] { background:var(--field); box-shadow:0 1px 4px #0002; font-weight:550; }
.compile { display:grid; flex:none; width:32px; height:32px; place-items:center; border-radius:50%; color:var(--action-ink); }
.compile:hover { background:var(--hover); }
.manuscript {
  position:absolute; top:70px; bottom:84px; background:var(--app-bg);
  -webkit-mask-image:linear-gradient(transparent, #000 18px); mask-image:linear-gradient(transparent, #000 18px);
}
.foot {
  position:absolute; bottom:0; height:84px; display:flex; align-items:center; justify-content:center; gap:9px;
  background:var(--app-bg); font-size:12px; color:var(--muted-ink); font-variant-numeric:tabular-nums; white-space:nowrap;
}
.foot button { padding:4px 6px; border-radius:12px; }
.grammar-status:empty { margin-left:-9px; }
.grammar-status:not(:empty)::before { content:"·"; margin-right:9px; }
.foot button:hover { background:var(--hover); color:var(--ink); }
@media (max-width:985px) { .project-name { display:none; } }
@media (min-width:986px) and (max-height:981px) { .manuscript { bottom:100px; } .foot { height:100px; } }
.sync-btn {
  @apply flex h-6 w-[12px] items-center justify-center rounded-sm bg-accent text-white shadow hover:bg-accent-hover disabled:bg-surface-muted disabled:opacity-60;
}
</style>
