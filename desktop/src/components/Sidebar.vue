<script setup lang="ts">
import { computed, h, nextTick, ref, watch } from "vue";
import { useHost } from "../lib/host";
import { decide, openPopover } from "../lib/overlay";
import { useDraft } from "../lib/drafts";
import { openTool } from "../lib/desk";
import type { FileNode } from "../lib/ipc";
import { basename, dirname } from "../lib/latex";
import { deletePath, findNode, targetFolder, newFile, newFolder, renamePath, state } from "../lib/store";
import { uploadFiles } from "../lib/actions";
import FileTreeItem from "./FileTreeItem.vue";
import Icon from "./Icon.vue";
import MenuItem from "./MenuItem.vue";
import NameField from "./NameField.vue";
import OutlinePanel from "./OutlinePanel.vue";
import Panel from "./Panel.vue";
import Dropdown from "./Dropdown.vue";

const host = useHost();
const compact = host.kind === "panel";
const selectedNode = computed(() => (state.selectedPath ? findNode(state.selectedPath) : null));
const list = ref<HTMLElement>();
const newButton = ref<HTMLButtonElement>();

// Both fields outlast the panel: another tool or Clear desk must not lose what was typed.
const creating = computed(() => useDraft("files-new", () => ({
  kind: null as typeof state.ui.fileModal, dir: "", name: "",
})).value);
const renaming = computed(() => useDraft("files-rename", () => ({ path: "", name: "" })).value);

const join = (dir: string, name: string) => (dir ? `${dir}/${name}` : name);
const taken = (dir: string, name: string) => (findNode(join(dir, name)) ? "That name is already used here." : undefined);

/** Counts requests, so that asking again brings the focus back to the field. */
const asked = ref(0);
function startNew(kind: "file" | "folder", dir = targetFolder()) {
  asked.value++;
  Object.assign(creating.value, { kind, dir });
  for (let path = dir; path; path = dirname(path)) state.expanded[path] = true;
}
// The menu bar asks through the store.
watch(() => state.ui.fileModal, kind => {
  if (!kind) return;
  state.ui.fileModal = null;
  startNew(kind);
}, { immediate: true });

function endNew() {
  Object.assign(creating.value, { kind: null, name: "" });
}
function cancelNew() {
  endNew();
  focusRow(state.selectedPath);
}
async function create(name: string) {
  const { kind, dir } = creating.value;
  endNew();
  await (kind === "folder" ? newFolder : newFile)(name, dir);
  focusRow(join(dir, name));
}

function startRename(path = state.selectedPath) {
  const node = path ? findNode(path) : null;
  if (node) Object.assign(renaming.value, { path: node.path, name: node.name });
}
function cancelRename() {
  const { path } = renaming.value;
  renaming.value.path = "";
  focusRow(path);
}
function checkRename(name: string) {
  const { path } = renaming.value;
  if (name.includes("/")) return "A name can’t contain /";
  if (name !== basename(path)) return taken(dirname(path), name);
}
async function rename(name: string) {
  const { path } = renaming.value;
  const to = join(dirname(path), name);
  renaming.value.path = "";
  if (to !== path) await renamePath(path, to);
  focusRow(findNode(to) ? to : path);
}
/** The field that had the focus is gone: its row or New takes it, unless something else did. */
function focusRow(path: string | null) {
  void nextTick(() => {
    if (document.activeElement !== document.body) return;
    const row = path ? list.value?.querySelector<HTMLElement>(`[data-path="${CSS.escape(path)}"] .tree-name`) : null;
    (row ?? newButton.value)?.focus({ preventScroll: true });
  });
}

/** The rows that are showing, with the new name's field as the first in its folder. */
const rows = computed(() => {
  const { kind, dir } = creating.value;
  const out: { node?: FileNode; depth: number; key: string }[] = [];
  const field = (depth: number) => out.push({ depth, key: "\0new" });
  const walk = (nodes: FileNode[], depth: number) => {
    for (const node of nodes) {
      out.push({ node, depth, key: node.path });
      if (!node.isDir || !state.expanded[node.path]) continue;
      if (kind && dir === node.path) field(depth + 1);
      walk(node.children ?? [], depth + 1);
    }
  };
  if (kind && (!dir || !findNode(dir))) field(0);
  walk(state.tree, 0);
  return out;
});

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
  const row = (event.currentTarget as HTMLElement).closest(".tree-row");
  const { clientX: x, clientY: y } = event;
  const anchor = row?.querySelector("[data-file-actions]") ?? (() => ({ left: x, right: x, top: y, bottom: y }));
  const path = node?.path ?? "";
  const dir = node?.isDir ? path : dirname(path);
  const item = (icon: string, label: string, run: () => void, more = {}) =>
    h(MenuItem, { icon, onSelect: run, ...more }, () => label);
  openPopover({
    id: "file-actions", anchor, menu: true, width: 208, label: node ? `Actions for ${node.name}` : "File actions",
    body: () => [
      ...(node ? [item("edit", "Rename", () => startRename(path))] : []),
      ...(path.endsWith(".tex") && path !== state.mainDocument ? [item("star", "Set as main document", () => setMain(path))] : []),
      ...(!node || node.isDir ? [
        item("note_add", "New file", () => startNew("file", dir)),
        item("create_new_folder", "New folder", () => startNew("folder", dir)),
      ] : []),
      item("upload", node ? "Upload here…" : "Upload…", () => void uploadFiles()),
      ...(node ? [h("div", { class: "menu-gap" }), item("delete", "Delete…", () => void askDelete(path), { danger: true })] : []),
    ],
  });
}
function hideSidebar() {
  state.ui.sidebarCollapsed = true;
}
function setMain(path: string) {
  state.mainDocument = path;
}
async function moveInto(from: string, toDir: string) {
  if (toDir === from || toDir.startsWith(from + "/") || dirname(from) === toDir) return;
  await renamePath(from, join(toDir, basename(from)));
  if (toDir) state.expanded[toDir] = true;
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
      <template v-if="compact">
        <Dropdown label="New" :width="180">
          <template #trigger="{ toggle, open }">
            <button ref="newButton" class="bar-button" aria-haspopup="menu" :aria-expanded="open" @click="toggle">
              <Icon name="add" :size="17" />New
            </button>
          </template>
          <MenuItem icon="note_add" @select="startNew('file')">New file</MenuItem>
          <MenuItem icon="create_new_folder" @select="startNew('folder')">New folder</MenuItem>
          <MenuItem icon="upload" @select="uploadFiles()">Upload…</MenuItem>
        </Dropdown>
        <span class="h-full flex-1" data-tauri-drag-region />
        <button class="bar-tool" title="Search project (⇧⌘F)" aria-label="Search project" @click="openTool('search')">
          <Icon name="search" :size="19" />
        </button>
      </template>
      <div v-else class="flex h-9 shrink-0 items-center gap-0.5 border-b border-divider px-1.5">
        <button class="bar-tool" title="New file" @click="startNew('file')"><Icon name="note_add" :size="19" /></button>
        <button class="bar-tool" title="New folder" @click="startNew('folder')"><Icon name="create_new_folder" :size="19" /></button>
        <button class="bar-tool" title="Upload" @click="uploadFiles()"><Icon name="upload" :size="19" /></button>
        <div class="flex-1" />
        <template v-if="selectedNode">
          <button class="bar-tool" title="Rename" @click="startRename()"><Icon name="edit" :size="18" /></button>
          <button class="bar-tool" title="Delete" @click="askDelete()"><Icon name="delete" :size="18" /></button>
        </template>
        <button class="bar-tool" title="Hide sidebar (⌥⌘B)" @click="hideSidebar()">
          <Icon name="keyboard_double_arrow_left" :size="19" />
        </button>
      </div>
    </template>

    <div
      class="min-h-full"
      :class="{ 'bg-accent/10': rootDragOver, 'px-1.5 py-1': !compact }"
      @contextmenu.self.prevent="openMenu($event, null)"
      @click.self="state.selectedPath = null"
      @dragover.self.prevent="rootDragOver = true"
      @dragleave.self="rootDragOver = false"
      @drop.self="onRootDrop"
    >
      <ul ref="list" aria-label="Project files">
        <template v-for="row in rows" :key="row.key">
          <FileTreeItem
            v-if="row.node"
            :node="row.node"
            :depth="row.depth"
            :name="renaming.path === row.node.path ? renaming.name : undefined"
            :check="checkRename"
            @menu="openMenu"
            @rename="startRename"
            @update:name="renaming.name = $event"
            @save="rename"
            @cancel="cancelRename"
            @move="moveInto"
          />
          <li v-else class="tree-row" :style="{ '--depth': row.depth }">
            <div class="tree-name">
              <span class="w-[15px] shrink-0" />
              <Icon :name="creating.kind === 'folder' ? 'folder' : 'description'" :size="17" />
              <NameField :key="creating.kind! + asked" v-model="creating.name"
                :label="creating.kind === 'folder' ? 'Folder name' : 'File name'"
                :placeholder="creating.kind === 'folder' ? 'Folder name' : 'File name'"
                :check="name => taken(creating.dir, name)" @save="create" @cancel="cancelNew" />
            </div>
          </li>
        </template>
      </ul>
      <p v-if="!rows.length" class="short-note">This folder is empty.</p>
      <OutlinePanel v-if="compact" compact />
    </div>
    <template v-if="!compact" #pinned><OutlinePanel /></template>
  </Panel>
</template>

<!-- Not scoped: the rows are FileTreeItem.vue's, and the new name's row is here. -->
<style>
.tree-row {
  --indent: min(var(--depth) * 16px, 50%);
  display:flex; align-items:center; gap:2px; min-height:34px; padding:0 4px 0 calc(5px + var(--indent));
  border-radius:10px; font-size:13.5px; cursor:pointer;
}
.tree-row:hover { background:var(--hover); }
.tree-row.current { background:var(--selected); color:var(--action-ink); font-weight:600; }
.tree-row.drop { outline:2px solid var(--focus); outline-offset:-2px; }
.tree-row .tree-name {
  display:flex; align-items:center; gap:7px; flex:1; min-width:0; align-self:stretch; padding:4px; border-radius:8px; text-align:left;
}
.tree-name > .material-symbols-outlined { flex:none; color:var(--muted-ink); }
.tree-row.current .tree-name > .material-symbols-outlined { color:inherit; }
.tree-more { display:grid; place-items:center; flex:none; width:28px; height:28px; border-radius:50%; color:var(--muted-ink); opacity:0; }
.tree-row:hover .tree-more, .tree-row:focus-within .tree-more, .tree-row.current .tree-more { opacity:1; }
.tree-more:hover { background:var(--hover); }
@media (hover: none) { .tree-more { opacity:1; } }
</style>
