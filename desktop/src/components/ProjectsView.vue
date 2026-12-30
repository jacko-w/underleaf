<script setup lang="ts">
import { isDarkUi, settings } from "../lib/settings";
import { computed, defineAsyncComponent, ref, watch } from "vue";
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
import ConfirmModal from "./ConfirmModal.vue";
import Dropdown from "./Dropdown.vue";
import Icon from "./Icon.vue";
import Logo from "./Logo.vue";
import MenuItem from "./MenuItem.vue";
import PromptModal from "./PromptModal.vue";

const OverleafModal = defineAsyncComponent(() => import("./OverleafModal.vue"));

const nextTheme = computed(() => isDarkUi() ? "light" : "dark");
const search = ref("");
const showOverleaf = ref(false);
const naming = ref(false);
const renaming = ref<RecentProject | null>(null);
const trashing = ref<RecentProject | null>(null);

// File → New Project from the menu bar.
watch(
  () => state.ui.newProjectRequested,
  (requested) => {
    if (!requested) return;
    state.ui.newProjectRequested = false;
    naming.value = true;
  },
  { immediate: true },
);

function folderName(root: string) {
  return root.split(/[\\/]/).filter(Boolean).pop() ?? root;
}

async function confirmRename(name: string) {
  const p = renaming.value;
  renaming.value = null;
  if (p) await renameProjectFolder(p.root, name);
}

async function moveTo(p: RecentProject) {
  const dest = await openDialog({ directory: true, title: `Move “${p.name}” to…` });
  if (typeof dest === "string") await moveProjectFolder(p.root, dest);
}

async function confirmTrash() {
  const p = trashing.value;
  trashing.value = null;
  if (p) await trashProject(p.root);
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
  naming.value = false;
  const parent = await openDialog({ directory: true, title: `Choose where to create “${name}”` });
  if (typeof parent === "string") await createProject(parent, name);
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
  <div class="projects-workspace h-full overflow-auto bg-app text-surface-fg">
    <main class="mx-auto max-w-[46rem] px-8 pt-[clamp(3rem,14vh,10rem)] pb-20">
      <header class="flex items-center gap-3">
        <Logo :size="36" />
        <h1 class="text-[30px] font-semibold tracking-tight">Underleaf</h1>
      </header>
      <div class="actions -mx-2 mt-6 flex flex-wrap gap-2 text-sm">
        <button @click="naming = true"><Icon name="add" :size="19" />New project</button>
        <button @click="openFolder"><Icon name="folder_open" :size="19" />Open folder…</button>
        <button @click="showOverleaf = true"><Icon name="cloud_download" :size="19" />Open from Overleaf…</button>
      </div>
      <div v-if="naming" class="mt-3">
        <PromptModal inline title="New project" label="Project name" confirm-label="Choose location…" @close="naming = false" @confirm="createBlank" />
      </div>
      <template v-if="state.recent.length">
        <div class="mt-10 mb-2 flex items-center justify-between gap-4 text-[13px] text-surface-muted">
          <h2 class="font-medium">Recently opened</h2>
          <label class="flex items-center gap-2 rounded-full px-3 py-1.5 focus-within:bg-sidebar-hover">
            <Icon name="search" :size="17" />
            <input v-model="search" type="search" aria-label="Search projects" placeholder="Search projects" class="w-32 bg-transparent text-surface-fg outline-none" />
          </label>
        </div>
        <ul class="-mx-3">
          <li v-for="p in filtered" :key="p.root">
            <div class="flex items-center gap-3 rounded-2xl px-3 hover:bg-sidebar-hover focus-within:bg-sidebar-hover">
              <button class="flex min-w-0 flex-1 items-center gap-4 py-3 text-left" :title="p.root" @click="openProject(p.root)">
                <span class="min-w-0 flex-1">
                  <span class="block truncate text-[16px] font-medium">{{ p.name }}</span>
                  <span class="block truncate text-[12px] text-surface-muted">{{ shortPath(p.root) }}</span>
                </span>
                <span class="shrink-0 text-[12px] text-surface-muted">{{ when(p.lastOpened) }}</span>
              </button>
              <Dropdown align="right" width="14rem" class="inline-block">
                <template #trigger="{ toggle, open }">
                  <button
                    class="rounded-full p-1 text-surface-muted hover:bg-sidebar-selected"
                    :class="{ 'bg-sidebar-selected': open }"
                    :aria-label="'Actions for ' + p.name"
                    @click="toggle"
                  >
                    <Icon name="more_horiz" :size="20" />
                  </button>
                </template>
                <MenuItem icon="open_in_new" @select="openProject(p.root)">Open</MenuItem>
                <MenuItem icon="edit" @select="renaming = p">Rename…</MenuItem>
                <MenuItem icon="drive_file_move" @select="moveTo(p)">Move to…</MenuItem>
                <MenuItem icon="folder_open" @select="ipc.revealInFileManager(p.root)">Show in Finder</MenuItem>
                <div class="my-1 border-t border-surface-border" />
                <MenuItem icon="playlist_remove" @select="forgetRecent(p.root)">Remove from list</MenuItem>
                <MenuItem icon="delete" danger @select="trashing = p">Move to Trash…</MenuItem>
              </Dropdown>
            </div>
            <PromptModal v-if="renaming?.root === p.root" inline title="Rename project"
              label="New folder name" :initial="folderName(p.root)" confirm-label="Rename"
              @close="renaming = null" @confirm="confirmRename" />
          </li>
        </ul>
        <p v-if="!filtered.length" class="py-4 text-sm text-surface-muted">No matching projects.</p>
      </template>
      <p v-else class="mt-8 text-sm text-surface-muted">Projects stay on your Mac. You choose when to sync with Overleaf.</p>
    </main>
    <button class="fixed bottom-4 left-4 grid size-10 place-items-center rounded-full bg-app hover:bg-sidebar-hover"
      :aria-label="`Switch to ${nextTheme} mode`" @click="settings.overallTheme = nextTheme">
      <Icon :name="nextTheme === 'light' ? 'light_mode' : 'dark_mode'" :size="19" />
    </button>

    <ConfirmModal
      v-if="trashing"
      title="Move to Trash"
      :message="`Move the folder “${folderName(trashing.root)}” and all its files to the Trash? You can restore it from the Trash in Finder.`"
      confirm-label="Move to Trash"
      danger
      @close="trashing = null"
      @confirm="confirmTrash"
    />
    <OverleafModal v-if="showOverleaf" @close="showOverleaf = false" />
  </div>
</template>

<style scoped>
.actions button {
  display:flex;
  align-items:center;
  gap:6px;
  padding:8px 10px;
  border-radius:14px;
  font-weight:500;
}
.actions button:hover { background:var(--sidebar-hover); }
.actions :deep(.material-symbols-outlined) { color:var(--action-ink); }
</style>
