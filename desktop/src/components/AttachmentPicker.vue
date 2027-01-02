<script setup lang="ts">
// Adds a selection, lines of an approved file or a review thread to what a request attaches.
import { computed, ref } from "vue";
import { research, type Attachment, type Folder } from "../lib/chat";
import { errorMessage } from "../lib/ipc";
import { overleaf, type CommentThread } from "../lib/overleaf";
import { editorBridge, notify, state } from "../lib/store";
import Btn from "./Btn.vue";
import Icon from "./Icon.vue";

const props = defineProps<{
  folders: Folder[];
  /** One under another with icons, not a row of buttons. */
  list?: boolean;
}>();
const emit = defineEmits<{ attach: [label: string, value: Attachment]; folder: [id: string] }>();

const button = computed(() => props.list ? "button" : Btn);
const as = computed(() => props.list ? { type: "button", class: "add-row" } : {});
const adding = ref<{ folder: string; contains: string; files: string[]; path: string; from: number; to: number }>();
const threads = ref<CommentThread[]>();
const usable = computed(() => props.folders.filter(f => f.available));

async function attempt(work: () => Promise<void>) {
  try {
    await work();
  } catch (error) {
    notify(errorMessage(error), "error");
  }
}

function addSelection() {
  const found = editorBridge.selection?.();
  const path = state.openPath;
  if (!path || !found?.text) return notify("Select some text in the editor first");
  const line = state.content.slice(0, found.position).split("\n").length;
  const end = line + found.text.replace(/\n$/, "").split("\n").length - 1;
  emit("attach", `${path}:${line}-${end}`, { kind: "selection", path, from: found.position, to: found.position + found.text.length });
}

function findFiles() {
  return attempt(async () => {
    const at = adding.value;
    if (!at) return;
    const { folder, contains } = at;
    const files = (await research.files(folder, contains)).map(f => f.path);
    // A slower, older search must not replace a newer one.
    if (adding.value?.folder === folder && adding.value.contains === contains) adding.value.files = files;
  });
}

function addFile() {
  threads.value = undefined;
  const folder = usable.value[0]?.id;
  if (!folder) return notify("Add a folder first");
  adding.value = { folder, contains: "", files: [], path: "", from: 1, to: 100 };
  void findFiles();
}

function attachExcerpt() {
  const at = adding.value;
  const folder = props.folders.find(f => f.id === at?.folder);
  if (!at || !folder || !at.path) return;
  if (!(at.from >= 1 && at.to >= at.from && at.to - at.from < 400)) return notify("Choose at most 400 lines");
  emit("folder", folder.id);
  emit("attach", `${folder.name}/${at.path}:${at.from}-${at.to}`,
    { kind: "excerpt", folder: folder.id, path: at.path, from: at.from, to: at.to });
  adding.value = undefined;
}

function addThread() {
  adding.value = undefined;
  return attempt(async () => {
    // The review saved by the last refresh; Overleaf is not contacted.
    threads.value = (await overleaf.cachedReview())?.comments.filter(t => !t.resolved) ?? [];
  });
}

function attachThread(thread: CommentThread) {
  emit("attach", `Thread on ${thread.path.replace(/^\//, "")}:${thread.line}`, { kind: "thread", id: thread.threadId });
  threads.value = undefined;
}

/** A removed folder's files can no longer be chosen. */
defineExpose({ close: () => { adding.value = undefined; } });
</script>

<template>
  <div class="flex flex-col gap-2">
    <div :class="list ? 'flex flex-col items-start' : 'flex flex-wrap gap-1.5'">
      <slot />
      <component :is="button" v-bind="as" @click="addSelection">
        <Icon v-if="list" name="text_select_start" :size="16" />Add selection
      </component>
      <component :is="button" v-bind="as" @click="addFile">
        <Icon v-if="list" name="note_add" :size="16" />Add file…
      </component>
      <component :is="button" v-if="state.info?.overleafName" v-bind="as" @click="addThread">
        <Icon v-if="list" name="add_comment" :size="16" />Add review thread
      </component>
    </div>

    <form v-if="adding" class="flex flex-col gap-1.5 rounded-xl bg-sidebar-hover p-2.5" @submit.prevent="attachExcerpt">
      <select v-model="adding.folder" aria-label="Folder" class="field" @change="adding.path = ''; findFiles()">
        <option v-for="folder in usable" :key="folder.id" :value="folder.id">{{ folder.name }}</option>
      </select>
      <input v-model="adding.contains" aria-label="Find a file" placeholder="Find a file" class="field" @input="findFiles" />
      <select v-model="adding.path" aria-label="File" class="field" size="5">
        <option v-for="file in adding.files" :key="file" :value="file">{{ file }}</option>
      </select>
      <div class="flex items-center gap-1.5">
        Lines
        <input v-model.number="adding.from" type="number" min="1" aria-label="First line" class="field w-20" />
        to
        <input v-model.number="adding.to" type="number" min="1" aria-label="Last line" class="field w-20" />
      </div>
      <div class="flex gap-1.5">
        <Btn type="submit" :disabled="!adding.path">Attach</Btn>
        <Btn @click="adding = undefined">Cancel</Btn>
      </div>
    </form>

    <div v-if="threads" class="rounded-xl bg-sidebar-hover p-2.5">
      <p v-if="!threads.length" class="text-surface-muted">No open threads in the saved review.</p>
      <ul class="max-h-40 overflow-y-auto">
        <li v-for="thread in threads" :key="thread.threadId">
          <button class="block w-full truncate text-left hover:underline" @click="attachThread(thread)">
            {{ thread.path.replace(/^\//, "") }}:{{ thread.line }} · {{ thread.selectedText }}
          </button>
        </li>
      </ul>
      <Btn class="mt-2" @click="threads = undefined">Cancel</Btn>
    </div>
  </div>
</template>

<style scoped>
.field { border:1px solid var(--surface-border); border-radius:8px; background:var(--surface); color:var(--surface-fg); padding:4px 8px; }
</style>
