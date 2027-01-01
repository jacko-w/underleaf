<script setup lang="ts">
import { computed, h, onBeforeUnmount, ref, watch } from "vue";
import { useHost } from "../lib/host";
import { decide, openPopover } from "../lib/overlay";
import type { FileNode } from "../lib/ipc";
import { basename, dirname } from "../lib/latex";
import { deletePath, findNode, targetFolder, newFile, newFolder, renamePath, state } from "../lib/store";
import { uploadFiles } from "../lib/actions";
import FileTreeItem from "./FileTreeItem.vue";
import Icon from "./Icon.vue";
import MenuItem from "./MenuItem.vue";
import OutlinePanel from "./OutlinePanel.vue";
import Panel from "./Panel.vue";
import PromptModal from "./PromptModal.vue";
import Dropdown from "./Dropdown.vue";

const host = useHost();
const compact = host.kind === "panel";
const renaming = ref<string | null>(null);
const selectedNode = computed(() => (state.selectedPath ? findNode(state.selectedPath) : null));
const actions = ref<HTMLElement>();

function startRename(path = state.selectedPath) {
  if (path) renaming.value = path;
}
async function askDelete(path = state.selectedPath) {
  if (!path) return;
  const ok = await decide({
    title: `Delete ${basename(path)}?`,
    message: "This removes it from your disk. It can’t be undone here.",
    confirm: "Delete",
    danger: true,
    still: () => !!findNode(path),
  });
  if (ok) await deletePath(path);
}

/** The actions for a file, a folder, or the project when nothing was under the pointer. */
function openMenu(event: MouseEvent, node: FileNode | null) {
  state.selectedPath = node?.path ?? null;
  state.ui.fileModal = null;
  const row = (event.currentTarget as HTMLElement).closest("[draggable]");
  const { clientX: x, clientY: y } = event;
  const anchor = row?.querySelector("[data-file-actions]") ?? row ?? actions.value
    ?? (() => ({ left: x, right: x, top: y, bottom: y }));
  const path = node?.path ?? "";
  const item = (icon: string, label: string, run: () => void, more = {}) =>
    h(MenuItem, { icon, onSelect: run, ...more }, () => label);
  const create = [
    item("note_add", "New file", () => setFileModal("file")),
    item("create_new_folder", "New folder", () => setFileModal("folder")),
  ];
  openPopover({
    id: "file-actions", anchor, menu: true, width: 208, label: node ? `Actions for ${node.name}` : "File actions",
    body: () => [
      ...(node ? [item("edit", "Rename", () => startRename(path))] : []),
      ...(path.endsWith(".tex") && path !== state.mainDocument ? [item("star", "Set as main document", () => setMain(path))] : []),
      ...(!node || node.isDir ? create : []),
      item("upload", node ? "Upload here…" : "Upload", () => void uploadFiles()),
      ...(node ? [h("div", { class: "menu-gap" }), item("delete", "Delete…", () => void askDelete(path), { danger: true })] : []),
    ],
  });
}
onBeforeUnmount(() => { if (compact) setFileModal(null); });
function hideSidebar() {
  state.ui.sidebarCollapsed = true;
}
function setFileModal(kind: typeof state.ui.fileModal) {
  state.ui.fileModal = kind;
}
function setMain(path: string) {
  state.mainDocument = path;
}
async function moveInto(from: string, toDir: string) {
  if (toDir === from || toDir.startsWith(from + "/") || dirname(from) === toDir) return;
  await renamePath(from, toDir ? `${toDir}/${basename(from)}` : basename(from));
  if (toDir) state.expanded[toDir] = true;
}
watch(() => state.ui.fileModal, kind => {
  if (compact && kind) state.ui.showOutline = false;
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
  <Panel title="Files" class="bg-sidebar text-sidebar-fg">
    <template #controls>
      <div v-if="compact" class="flex min-w-0 flex-1 items-center gap-1 text-[13px]">
        <button class="tab" :aria-pressed="!state.ui.showOutline" @click="state.ui.showOutline = false">Files</button>
        <button class="tab" :aria-pressed="state.ui.showOutline" @click="state.ui.showOutline = true">Outline</button>
        <span class="flex-1" data-tauri-drag-region />
        <Dropdown label="File actions" :width="180">
          <template #trigger="{ toggle }">
            <button ref="actions" class="tree-btn" title="File actions" aria-haspopup="menu" @click="toggle"><Icon name="more_horiz" :size="18" /></button>
          </template>
          <MenuItem icon="note_add" @select="setFileModal('file')">New file</MenuItem>
          <MenuItem icon="create_new_folder" @select="setFileModal('folder')">New folder</MenuItem>
          <MenuItem icon="upload" @select="uploadFiles()">Upload</MenuItem>
        </Dropdown>
      </div>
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
    </template>

    <div
      v-if="!compact || !state.ui.showOutline"
      class="min-h-full"
      :class="{ 'bg-accent/10': rootDragOver, 'py-1': !compact }"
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
        />
      </ul>
      <p v-if="!state.tree.length" class="px-4 py-3 text-[12px] text-sidebar-muted">This folder is empty.</p>
    </div>
    <OutlinePanel v-if="compact && state.ui.showOutline" compact />
    <template v-if="!compact" #pinned><OutlinePanel /></template>

    <PromptModal
      v-if="!compact && state.ui.fileModal"
      :key="state.ui.fileModal"
      :title="state.ui.fileModal === 'file' ? 'Add files' : 'Add folder'"
      :label="state.ui.fileModal === 'file' ? 'File name' : 'Folder name'"
      :initial="state.ui.fileModal === 'file' ? 'name.tex' : ''"
      select-stem
      @close="setFileModal(null)"
      @confirm="createItem"
    />
  </Panel>
</template>

<style scoped>
@reference "../style.css";
.tab { height:28px; padding:0 10px; border-radius:14px; }
.tab[aria-pressed=true] { background:var(--hover); font-weight:600; }
.tree-btn {
  @apply flex h-7 w-7 items-center justify-center rounded-full text-sidebar-fg hover:bg-sidebar-hover;
}
</style>
