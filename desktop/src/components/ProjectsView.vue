<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { desk, frame, openTool } from "../lib/desk";
import { paperWidth } from "../lib/layers";
import { decide } from "../lib/overlay";
import { useDraft } from "../lib/drafts";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  createProject,
  forgetRecent,
  moveProjectFolder,
  openProject,
  renameProjectFolder,
  state,
  trashProject,
  type RecentProject,
} from "../lib/store";
import { ipc } from "../lib/ipc";
import Dropdown from "./Dropdown.vue";
import Icon from "./Icon.vue";
import Logo from "./Logo.vue";
import MenuItem from "./MenuItem.vue";
import NameField from "./NameField.vue";

const search = ref("");
// Both names are typed in the list, and stay there while a panel or a folder picker is open.
const creating = useDraft("projects-new", () => ({ open: false, name: "" }));
const renaming = useDraft("projects-rename", () => ({ root: "", name: "" }));
const newField = ref<InstanceType<typeof NameField>>();
const choosing = ref(false);

async function startNew() {
  creating.value.open = true;
  await nextTick();
  newField.value?.focus();
}
function endNew() {
  Object.assign(creating.value, { open: false, name: "" });
}

// File → New Project from the menu bar.
watch(
  () => state.ui.newProjectRequested,
  (requested) => {
    if (!requested) return;
    state.ui.newProjectRequested = false;
    void startNew();
  },
  { immediate: true },
);

function folderName(root: string) {
  return root.split(/[\\/]/).filter(Boolean).pop() ?? root;
}

function startRename(p: RecentProject) {
  Object.assign(renaming.value, { root: p.root, name: folderName(p.root) });
}
function endRename() {
  const { root } = renaming.value;
  renaming.value.root = "";
  focusProject(root);
}
async function rename(name: string) {
  const { root } = renaming.value;
  renaming.value.root = "";
  if (name !== folderName(root)) await renameProjectFolder(root, name);
  const moved = root.replace(/[^\\/]+[\\/]*$/, name);
  focusProject(state.recent.some((p) => p.root === moved) ? moved : root);
}
const list = ref<HTMLElement>();
/** The field that had the focus is gone: its project takes it, unless something else did. */
function focusProject(root: string) {
  void nextTick(() => {
    if (document.activeElement !== document.body) return;
    list.value?.querySelector<HTMLElement>(`[data-root="${CSS.escape(root)}"]`)?.focus();
  });
}
const checkName = (name: string) => (name.includes("/") ? "A name can’t contain /" : undefined);

async function moveTo(p: RecentProject) {
  const dest = await openDialog({ directory: true, title: `Move “${p.name}” to…` });
  if (typeof dest === "string") await moveProjectFolder(p.root, dest);
}

async function trash(p: RecentProject) {
  const ok = await decide({
    title: "Move to Trash?",
    message: `“${folderName(p.root)}” and all its files go to the Trash. You can restore the folder in Finder.`,
    confirm: "Move to Trash",
    danger: true,
  });
  if (ok) await trashProject(p.root);
}
const filtered = computed(() =>
  [...state.recent]
    .sort((a, b) => b.lastOpened - a.lastOpened)
    .filter((p) => p.name.toLowerCase().includes(search.value.toLowerCase()) || p.root.toLowerCase().includes(search.value.toLowerCase())),
);

async function openFolder() {
  const dir = await openDialog({ directory: true, title: "Open LaTeX project folder" });
  if (typeof dir === "string") await openProject(dir);
}

async function createBlank(name: string) {
  if (choosing.value) return;
  choosing.value = true;
  try {
    const parent = await openDialog({ directory: true, title: `Choose where to create “${name}”` });
    if (typeof parent !== "string") return;
    endNew();
    await createProject(parent, name);
  } finally {
    choosing.value = false;
  }
}

function when(ts: number) {
  const diff = (Date.now() - ts) / 1000;
  if (diff < 60) return "just now";
  if (diff < 3600) return `${Math.round(diff / 60)} minutes ago`;
  if (diff < 86400) return `${Math.round(diff / 3600)} hours ago`;
  return new Date(ts).toLocaleDateString();
}
function shortPath(root: string) {
  return root.replace(/^\/Users\/[^/]+/, "~");
}
</script>

<template>
  <!-- The colour is behind the fade, so nothing shows through it. -->
  <div class="h-full bg-app text-surface-fg"><div class="projects-workspace h-full overflow-auto">
    <div class="absolute inset-x-0 top-0 h-12" data-tauri-drag-region />
    <!-- The list keeps its width and slides beside an open panel, as the page does. Its title
         sits on the window buttons' row, as a project's does. -->
    <main class="relative pt-[18px] pb-28" :class="{ invisible: !frame.paper }"
      :style="{ marginLeft: frame.start + 'px', width: paperWidth(desk.width) + 'px' }">
      <header class="flex h-8 items-center gap-2" data-tauri-drag-region>
        <Logo :size="22" class="pointer-events-none" />
        <h1 class="pointer-events-none text-[15px] font-semibold">Underleaf</h1>
      </header>
      <div class="actions mt-6 flex flex-wrap gap-1.5">
        <button @click="startNew"><Icon name="add" :size="18" />New project</button>
        <button @click="openFolder"><Icon name="folder_open" :size="18" />Open folder…</button>
        <button @click="openTool('overleaf')"><Icon name="cloud_download" :size="18" />Open from Overleaf…</button>
      </div>
      <div v-if="state.recent.length" class="mt-7 mb-2.5 flex items-center justify-between gap-4 pl-4">
        <h2 class="text-[12.5px] font-medium text-surface-muted">Recently opened</h2>
        <label class="finder">
          <Icon name="search" :size="16" />
          <input v-model="search" type="search" aria-label="Search projects" placeholder="Search projects" />
        </label>
      </div>
      <ul ref="list" class="flex flex-col gap-2.5" :class="{ 'mt-6': !state.recent.length }">
        <li v-if="creating.open" class="tile px-4 py-3">
          <NameField ref="newField" v-model="creating.name" label="Project name" placeholder="Project name"
            :check="checkName" @save="createBlank" @cancel="endNew" />
          <p class="mt-1 text-[12px] text-surface-muted">Press Return to choose where it goes.</p>
        </li>
        <li v-for="p in filtered" :key="p.root" class="tile flex items-center gap-1 pr-3">
          <div v-if="renaming.root === p.root" class="min-w-0 flex-1 py-3 pl-4">
            <NameField v-model="renaming.name" label="Folder name" :initial="folderName(p.root)" :check="checkName"
              @save="rename" @cancel="endRename" />
            <span class="mt-1 block truncate text-[12px] text-surface-muted">{{ shortPath(p.root) }}</span>
          </div>
          <button v-else class="flex min-w-0 flex-1 items-center gap-4 rounded-[14px] py-3 pl-4 pr-1 text-left"
            :data-root="p.root" :title="p.root" @click="openProject(p.root)">
            <span class="min-w-0 flex-1">
              <span class="block truncate text-[15px] font-semibold">{{ p.name }}</span>
              <span class="block truncate text-[12.5px] text-surface-muted">{{ shortPath(p.root) }}</span>
            </span>
            <span class="shrink-0 text-[12px] text-surface-muted">{{ when(p.lastOpened) }}</span>
          </button>
          <Dropdown :label="'Actions for ' + p.name" :width="224">
            <template #trigger="{ toggle, open }">
              <button class="bar-tool" :aria-label="'Actions for ' + p.name" aria-haspopup="menu" :aria-expanded="open"
                @click="toggle">
                <Icon name="more_horiz" :size="19" />
              </button>
            </template>
            <MenuItem icon="open_in_new" @select="openProject(p.root)">Open</MenuItem>
            <MenuItem icon="edit" @select="startRename(p)">Rename</MenuItem>
            <MenuItem icon="drive_file_move" @select="moveTo(p)">Move to…</MenuItem>
            <MenuItem icon="folder_open" @select="ipc.revealInFileManager(p.root)">Show in Finder</MenuItem>
            <div class="menu-gap" />
            <MenuItem icon="playlist_remove" @select="forgetRecent(p.root)">Remove from list</MenuItem>
            <MenuItem icon="delete" danger @select="trash(p)">Move to Trash…</MenuItem>
          </Dropdown>
        </li>
      </ul>
      <p v-if="state.recent.length && !filtered.length" class="pl-4 text-[13px] text-surface-muted">No matching projects.</p>
      <p v-else-if="!state.recent.length && !creating.open" class="pl-4 text-[13px] text-surface-muted">No recent projects.</p>
    </main>
  </div></div>
</template>

<style scoped>
/* The list fades out beneath the corner buttons, as the page does in a project. */
.projects-workspace { -webkit-mask-image:linear-gradient(black calc(100% - 92px), transparent calc(100% - 28px)); mask-image:linear-gradient(black calc(100% - 92px), transparent calc(100% - 28px)); }
.actions button {
  display:flex; height:32px; align-items:center; gap:6px; padding:0 11px 0 9px; border-radius:999px;
  background:var(--panel); font-size:13px; font-weight:600;
}
.actions button:hover, .tile:hover { background-image:linear-gradient(var(--hover), var(--hover)); }
.actions :deep(.material-symbols-outlined) { color:var(--action-ink); }
.tile { border-radius:14px; background-color:var(--panel); }
.finder {
  display:flex; height:30px; min-width:0; align-items:center; gap:6px; padding:0 10px; border-radius:15px;
  color:var(--muted-ink); background:var(--panel);
}
.finder:focus-within { outline:2px solid var(--focus); }
.finder input { width:11rem; min-width:0; background:none; color:var(--ink); font-size:13px; outline:none; }
.projects-workspace :is(button):focus-visible { outline:2px solid var(--focus); outline-offset:1px; }
</style>
