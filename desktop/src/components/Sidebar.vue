<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import type { FileNode } from "../lib/ipc";
import { basename, dirname } from "../lib/latex";
import { deletePath, findNode, targetFolder, newFile, newFolder, renamePath, state } from "../lib/store";
import { uploadFiles } from "../lib/actions";
import ConfirmModal from "./ConfirmModal.vue";
import FileTreeItem from "./FileTreeItem.vue";
import Icon from "./Icon.vue";
import MenuItem from "./MenuItem.vue";
import OutlinePanel from "./OutlinePanel.vue";
import PromptModal from "./PromptModal.vue";
import Dropdown from "./Dropdown.vue";

const props = defineProps<{ compact?: boolean }>();
const modal = ref<null | "delete">(null);
const renaming = ref<string | null>(null);
const deleteTarget = ref<string | null>(null);
const selectedNode = computed(() => (state.selectedPath ? findNode(state.selectedPath) : null));

function startRename(path = state.selectedPath) {
  if (path) renaming.value = path;
}
function askDelete(path = state.selectedPath) {
  if (!path) return;
  deleteTarget.value = path;
  modal.value = "delete";
  if (props.compact) nextTick(() => document.querySelector<HTMLButtonElement>("[data-cancel-delete]")?.focus());
}
async function confirmDelete() {
  modal.value = null;
  if (deleteTarget.value) await deletePath(deleteTarget.value);
}

// Context menu
let trigger: HTMLButtonElement | null = null;
const menu = ref<{ x: number; y: number; node: FileNode | null } | null>(null);
function openMenu(e: MouseEvent, node: FileNode | null) {
  if (props.compact && menu.value?.node === node) return closeMenu();
  state.selectedPath = node?.path ?? null;
  const row = (e.currentTarget as HTMLElement).closest("[draggable]");
  trigger = row?.querySelector<HTMLButtonElement>("[data-file-actions]") ?? null;
  modal.value = null;
  state.ui.fileModal = null;
  menu.value = { x: e.clientX, y: e.clientY, node };
  document.addEventListener("mousedown", closeMenuOutside);
  document.addEventListener("keydown", onMenuKey, true);
  nextTick(() => {
    const panel = document.querySelector<HTMLElement>("[data-context-menu]");
    if (!panel || !menu.value) return;
    if (panel.classList.contains("fixed")) {
      menu.value.x = Math.max(8, Math.min(menu.value.x, innerWidth - panel.offsetWidth - 8));
      menu.value.y = Math.max(8, Math.min(menu.value.y, innerHeight - panel.offsetHeight - 8));
    }
    panel.querySelector<HTMLElement>("button")?.focus();
  });
}
function onMenuKey(e: KeyboardEvent) {
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    const items = [...document.querySelectorAll<HTMLButtonElement>("[data-context-menu] button:enabled")];
    const index = items.findIndex(el => el === document.activeElement);
    const step = e.key === "ArrowDown" ? 1 : -1;
    items[(index + step + items.length) % items.length]?.focus();
    e.preventDefault();
    e.stopPropagation();
    return;
  }
  if (e.key !== "Escape") return;
  e.stopPropagation();
  e.preventDefault();
  closeMenu();
  trigger?.focus();
}
function closeMenu() {
  menu.value = null;
  document.removeEventListener("mousedown", closeMenuOutside);
  document.removeEventListener("keydown", onMenuKey, true);
}
function closeMenuOutside(e: MouseEvent) {
  if (!(e.target as HTMLElement).closest("[data-context-menu], [data-file-actions]")) closeMenu();
}
onBeforeUnmount(() => {
  closeMenu();
  if (props.compact) setFileModal(null);
});
function hideSidebar() {
  state.ui.sidebarCollapsed = true;
}
function setFileModal(kind: typeof state.ui.fileModal) {
  state.ui.fileModal = kind;
}
function setMain(path: string) {
  state.mainDocument = path;
}
function menuAction(fn: (path: string) => void) {
  const path = menu.value?.node?.path ?? "";
  closeMenu();
  fn(path);
}

async function moveInto(from: string, toDir: string) {
  if (toDir === from || toDir.startsWith(from + "/") || dirname(from) === toDir) return;
  await renamePath(from, toDir ? `${toDir}/${basename(from)}` : basename(from));
  if (toDir) state.expanded[toDir] = true;
}
watch(() => state.ui.fileModal, kind => {
  if (props.compact && kind) {
    state.ui.showOutline = false;
    modal.value = null;
  }
}, { immediate: true });

function createItem(name: string) {
  const create = state.ui.fileModal === "folder" ? newFolder : newFile;
  setFileModal(null);
  void create(name);
}

const rootDragOver = ref(false);
function onRootDrop(e: DragEvent) {
  rootDragOver.value = false;
  const from = e.dataTransfer?.getData("text/x-texcraft-path");
  if (from) void moveInto(from, "");
}
</script>

<template>
  <aside class="flex h-full min-w-0 flex-col bg-sidebar text-sidebar-fg">
    <header v-if="compact" class="flex shrink-0 items-center gap-3 px-1 py-1 text-[13px]">
      <button class="pl-2" :aria-pressed="!state.ui.showOutline" :class="{ 'font-semibold': !state.ui.showOutline }"
        @click="state.ui.showOutline = false">Files</button>
      <button :aria-pressed="state.ui.showOutline" :class="{ 'font-semibold': state.ui.showOutline }"
        @click="state.ui.showOutline = true">Outline</button>
      <span class="flex-1" />
      <Dropdown align="right" width="11rem">
        <template #trigger="{ toggle }">
          <button class="tree-btn" title="File actions" @click="toggle"><Icon name="more_horiz" :size="18" /></button>
        </template>
        <MenuItem icon="note_add" @select="setFileModal('file')">New file</MenuItem>
        <MenuItem icon="create_new_folder" @select="setFileModal('folder')">New folder</MenuItem>
        <MenuItem icon="upload" @select="uploadFiles()">Upload</MenuItem>
      </Dropdown>
      <slot />
    </header>
    <div v-else class="flex h-9 shrink-0 items-center gap-0.5 border-b border-divider px-1.5">
      <button class="tree-btn" title="New file" @click="state.ui.fileModal = 'file'"><Icon name="note_add" :size="19" /></button>
      <button class="tree-btn" title="New folder" @click="state.ui.fileModal = 'folder'"><Icon name="create_new_folder" :size="19" /></button>
      <button class="tree-btn" title="Upload" @click="uploadFiles()"><Icon name="upload" :size="19" /></button>
      <div class="flex-1" />
      <template v-if="selectedNode">
        <button class="tree-btn" title="Rename" @click="startRename()"><Icon name="edit" :size="18" /></button>
        <button class="tree-btn" title="Delete" @click="askDelete()"><Icon name="delete" :size="18" /></button>
      </template>
      <div class="mx-0.5 h-5 border-l border-divider" />
      <button class="tree-btn" title="Hide sidebar (⌥⌘B)" @click="hideSidebar()">
        <Icon name="keyboard_double_arrow_left" :size="19" />
      </button>
    </div>

    <div
      v-show="!compact || !state.ui.showOutline"
      class="min-h-0 flex-1 overflow-auto py-1"
      :class="{ 'bg-accent/10': rootDragOver }"
      @contextmenu.self.prevent="openMenu($event, null)"
      @click.self="state.selectedPath = null"
      @dragover.self.prevent="rootDragOver = true"
      @dragleave.self="rootDragOver = false"
      @drop.self="onRootDrop"
    >
      <PromptModal v-if="compact && state.ui.fileModal" :key="state.ui.fileModal" inline
        :title="targetFolder() || 'Project root'"
        :label="state.ui.fileModal === 'file' ? 'File name' : 'Folder name'"
        :initial="state.ui.fileModal === 'file' ? 'name.tex' : ''" select-stem
        @close="setFileModal(null)" @confirm="createItem" />
      <ul>
        <FileTreeItem
          v-for="node in state.tree"
          :key="node.path"
          :node="node"
          :depth="0"
          :renaming="renaming"
          :compact="compact"
          @contextmenu="openMenu"
          @start-rename="startRename"
          @end-rename="renaming = null"
          @drop="moveInto"
        >
          <template #default="{ node: item }">
            <div v-if="compact && menu?.node?.path === item.path" data-context-menu class="file-actions">
              <button @click="menuAction(startRename)">Rename</button>
              <button v-if="item.path.endsWith('.tex') && item.path !== state.mainDocument"
                @click="menuAction(setMain)">Set as main document</button>
              <button v-if="item.isDir" @click="menuAction(() => setFileModal('file'))">New file</button>
              <button v-if="item.isDir" @click="menuAction(() => setFileModal('folder'))">New folder</button>
              <button @click="menuAction(() => uploadFiles())">Upload here…</button>
              <button class="text-danger" @click="menuAction(askDelete)">Delete…</button>
            </div>
            <div v-if="compact && modal === 'delete' && deleteTarget === item.path" class="file-actions"
              @keydown.esc.stop.prevent="modal = null">
              <p class="break-words p-2">Permanently delete {{ item.name }} from disk?</p>
              <div class="flex justify-between">
                <button data-cancel-delete @click="modal = null">Cancel</button>
                <button class="text-danger" @click="confirmDelete">Delete</button>
              </div>
            </div>
          </template>
        </FileTreeItem>
      </ul>
      <p v-if="!state.tree.length" class="px-4 py-3 text-[12px] text-sidebar-muted">This folder is empty.</p>
    </div>

    <OutlinePanel v-if="!compact || state.ui.showOutline" :compact="compact" />

    <!-- Right-click menu -->
    <Teleport to="body">
      <div
        v-if="menu && (!compact || !menu.node)"
        data-context-menu
        class="fixed z-[150] max-h-[calc(100vh-16px)] overflow-y-auto w-56 rounded-md border border-surface-border bg-surface py-1 text-surface-fg shadow-xl"
        :style="{ left: `${menu.x}px`, top: `${menu.y}px` }"
      >
        <template v-if="menu.node">
          <MenuItem icon="edit" @select="menuAction(startRename)">Rename</MenuItem>
          <MenuItem icon="delete" danger @select="menuAction(askDelete)">Delete</MenuItem>
          <MenuItem
            v-if="menu.node.path.endsWith('.tex')"
            icon="star"
            :checked="state.mainDocument === menu.node.path"
            @select="menuAction(setMain)"
            >Set as main document</MenuItem
          >
          <div class="my-1 border-t border-surface-border" />
        </template>
        <MenuItem icon="note_add" @select="menuAction(() => setFileModal('file'))">New file</MenuItem>
        <MenuItem icon="create_new_folder" @select="menuAction(() => setFileModal('folder'))">New folder</MenuItem>
        <MenuItem icon="upload" @select="menuAction(() => uploadFiles())">Upload</MenuItem>
      </div>
    </Teleport>

    <PromptModal
      v-if="!compact && state.ui.fileModal === 'file'"
      title="Add files"
      label="File name"
      initial="name.tex"
      select-stem
      @close="setFileModal(null)"
      @confirm="(n) => { setFileModal(null); newFile(n); }"
    />
    <PromptModal
      v-if="!compact && state.ui.fileModal === 'folder'"
      title="Add folder"
      label="Folder name"
      @close="setFileModal(null)"
      @confirm="(n) => { setFileModal(null); newFolder(n); }"
    />
    <ConfirmModal
      v-if="!compact && modal === 'delete' && deleteTarget"
      title="Delete"
      :message="`Are you sure you want to permanently delete ${deleteTarget}? This removes it from disk.`"
      confirm-label="Delete"
      danger
      @close="modal = null"
      @confirm="confirmDelete"
    />
  </aside>
</template>

<style scoped>
@reference "../style.css";
.file-actions { margin:2px 6px 6px; padding:6px; border-radius:14px; background:var(--sidebar-hover); font-size:13px; }
.file-actions button { padding:7px 10px; text-align:left; border-radius:9px; }
.file-actions > button { display:block; width:100%; }
.file-actions button:hover { background:var(--surface-hover); }
.tree-btn {
  @apply flex h-7 w-7 items-center justify-center rounded text-sidebar-fg hover:bg-sidebar-hover;
}
</style>
