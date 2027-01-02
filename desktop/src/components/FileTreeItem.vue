<script setup lang="ts">
// One row of the file tree. Sidebar.vue lists the rows that are showing.
import { computed, ref } from "vue";
import type { FileNode } from "../lib/ipc";
import { showFigure } from "../lib/imagePreview";
import { fileKind, openFile, state } from "../lib/store";
import { iconForFile } from "./fileIcons";
import Icon from "./Icon.vue";
import NameField from "./NameField.vue";

const props = defineProps<{
  node: FileNode;
  depth: number;
  /** The new name while the row is being renamed. */
  name?: string;
  check?: (name: string) => string | undefined;
}>();
const emit = defineEmits<{
  menu: [e: MouseEvent, node: FileNode];
  rename: [path: string];
  "update:name": [name: string];
  save: [name: string];
  cancel: [];
  move: [from: string, toDir: string];
}>();

const expanded = computed(() => !!state.expanded[props.node.path]);
const selected = computed(() => state.selectedPath === props.node.path);
const isMain = computed(() => state.mainDocument === props.node.path);
const renaming = computed(() => props.name !== undefined);
const icon = computed(() =>
  props.node.isDir ? (expanded.value ? "folder_open" : "folder") : iconForFile(props.node.path).icon,
);
const dragOver = ref(false);

function onClick() {
  if (!props.node.isDir && fileKind(props.node.path) === "image") {
    showFigure({ path: props.node.path });
    return;
  }
  state.selectedPath = props.node.path;
  if (props.node.isDir) state.expanded[props.node.path] = !expanded.value;
  else void openFile(props.node.path);
}

function onDragStart(e: DragEvent) {
  e.dataTransfer?.setData("text/x-texcraft-path", props.node.path);
  if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
}
function onDragOver(e: DragEvent) {
  if (!props.node.isDir || !e.dataTransfer?.types.includes("text/x-texcraft-path")) return;
  e.preventDefault();
  dragOver.value = true;
}
function onDrop(e: DragEvent) {
  dragOver.value = false;
  const from = e.dataTransfer?.getData("text/x-texcraft-path");
  if (!from || !props.node.isDir) return;
  e.preventDefault();
  e.stopPropagation();
  emit("move", from, props.node.path);
}
</script>

<template>
  <li>
    <div class="tree-row" :class="{ current: selected, drop: dragOver }" :style="{ '--depth': depth }"
      :data-path="node.path" :draggable="!renaming" :title="renaming ? undefined : node.path"
      @contextmenu.prevent="emit('menu', $event, node)"
      @dragstart="onDragStart" @dragover="onDragOver" @dragleave="dragOver = false" @drop="onDrop">
      <component :is="renaming ? 'div' : 'button'" class="tree-name"
        :aria-current="!renaming && selected ? 'true' : undefined"
        :aria-expanded="!renaming && node.isDir ? expanded : undefined"
        v-on="renaming ? {} : { click: onClick, dblclick: () => !node.isDir && emit('rename', node.path) }">
        <Icon v-if="node.isDir" :name="expanded ? 'expand_more' : 'chevron_right'" :size="15" />
        <span v-else class="w-[15px] shrink-0" />
        <Icon :name="icon" :size="17" :fill="node.isDir || selected" />
        <NameField v-if="renaming" :model-value="name!" :initial="node.name" :select-stem="!node.isDir"
          :label="'New name for ' + node.name" :check="check"
          @update:model-value="emit('update:name', $event)" @save="emit('save', $event)" @cancel="emit('cancel')" />
        <span v-else class="truncate">{{ node.name }}</span>
      </component>
      <Icon v-if="isMain && !renaming" name="star" :size="14" fill class="shrink-0" role="img"
        aria-label="Main document" title="Main document" />
      <button v-if="!renaming" data-file-actions class="tree-more" :aria-label="'Actions for ' + node.name"
        aria-haspopup="menu" @click.stop="emit('menu', $event, node)">
        <Icon name="more_horiz" :size="17" />
      </button>
    </div>
  </li>
</template>
