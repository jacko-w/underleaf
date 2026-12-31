<script setup lang="ts">
// A read-only research conversation with Claude. Nothing is sent without a click, and nothing here
// writes to the manuscript.
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { ai, MODELS, type AiStatus } from "../lib/ai";
import {
  attach, chat, checks, detach, discardPreview, newConversation, prepare, research, send, stop, visibleSections,
  type Excerpt, type Folder, type Target,
} from "../lib/chat";
import { errorMessage } from "../lib/ipc";
import { overleaf, type CommentThread } from "../lib/overleaf";
import { settings } from "../lib/settings";
import { editorBridge, flushSave, gotoLocation, notify, state } from "../lib/store";
import Btn from "./Btn.vue";
import Icon from "./Icon.vue";
import SectionPicker from "./SectionPicker.vue";

defineProps<{ compact?: boolean }>();
defineEmits<{ close: [] }>();

const status = ref<AiStatus>();
const scopeOpen = ref(false);
const foldersOpen = ref(false);
const folders = ref<Folder[]>([]);
const adding = ref<{ folder: string; contains: string; files: string[]; path: string; from: number; to: number }>();
const threads = ref<CommentThread[]>();
const shown = ref<{ key: string; excerpt: Excerpt }>();
const scroller = ref<HTMLElement>();

const model = computed(() => chat.model || MODELS[settings.aiModel]);
const usable = computed(() => folders.value.filter(f => f.available));
const goesStraight = computed(() => chat.turns.length > 0 && !chat.ended && !chat.attachments.length);
const count = (n: number, one: string) => `${n} ${n === 1 ? one : one + "s"}`;
const summary = computed(() => [
  count(chat.sections.length, "section"),
  count(chat.folders.length, "folder"),
  count(chat.attachments.length, "attachment"),
].join(" · "));

async function attempt(work: () => Promise<void>) {
  try {
    await work();
  } catch (error) {
    chat.error = errorMessage(error);
  }
}

async function check() {
  await attempt(async () => { status.value = await ai.status(); });
}

async function save() {
  await flushSave();
  if (state.saveState === "error" || state.conflict) throw new Error("Save your changes first.");
}

function submit() {
  if (status.value && !status.value.problem) void prepare(settings.aiModel, save);
}

function keys(event: KeyboardEvent) {
  if (event.key !== "Enter" || !(event.metaKey || event.ctrlKey)) return;
  // The window's handler would recompile.
  event.preventDefault();
  event.stopPropagation();
  if (event.repeat) return;
  if (chat.preview) void send();
  else submit();
}

function fill(text: string) {
  chat.question = chat.question.trim() ? `${chat.question.trimEnd()}\n${text}` : text;
  discardPreview();
}

function chooseSections(_: number, ids: string[]) {
  if (ids.join() === chat.sections.join()) return;
  chat.sections = ids;
  discardPreview();
}

function tick(id: string, on: boolean) {
  chat.folders = chat.folders.filter(f => f !== id);
  if (on) chat.folders.push(id);
  discardPreview();
}

function addFolder() {
  return attempt(async () => {
    const known = new Set(folders.value.map(f => f.id));
    folders.value = await research.addFolder();
    for (const folder of folders.value) if (!known.has(folder.id) && folder.available) tick(folder.id, true);
  });
}

function removeFolder(id: string) {
  return attempt(async () => {
    folders.value = await research.removeFolder(id);
    tick(id, false);
    chat.attachments = chat.attachments.filter(a => a.value.kind !== "excerpt" || a.value.folder !== id);
    adding.value = undefined;
  });
}

function addSelection() {
  const found = editorBridge.selection?.();
  const path = state.openPath;
  if (!path || !found?.text) return notify("Select some text in the editor first");
  const line = state.content.slice(0, found.position).split("\n").length;
  const end = line + found.text.replace(/\n$/, "").split("\n").length - 1;
  attach(`${path}:${line}-${end}`, { kind: "selection", path, from: found.position, to: found.position + found.text.length });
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
  const folder = folders.value.find(f => f.id === at?.folder);
  if (!at || !folder || !at.path) return;
  if (!(at.from >= 1 && at.to >= at.from && at.to - at.from < 400)) return notify("Choose at most 400 lines");
  if (!chat.folders.includes(folder.id)) tick(folder.id, true);
  attach(`${folder.name}/${at.path}:${at.from}-${at.to}`, { kind: "excerpt", folder: folder.id, path: at.path, from: at.from, to: at.to });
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
  attach(`Thread on ${thread.path.replace(/^\//, "")}:${thread.line}`, { kind: "thread", id: thread.threadId });
  threads.value = undefined;
}

function open(target: Target | null, key: string) {
  if (!target) return;
  if (target.kind === "source") return void gotoLocation(target.path, target.line);
  if (shown.value?.key === key) return void (shown.value = undefined);
  void attempt(async () => {
    const excerpt = await research.excerpt(target.folder, target.path, target.from, Math.min(target.to, target.from + 399));
    shown.value = { key, excerpt };
  });
}

function reset() {
  newConversation();
  shown.value = undefined;
}

function openSettings() {
  state.ui.settingsTab = "claude";
  state.ui.settingsOpen = true;
}

// Follow the answer unless the author has scrolled back.
watch(() => [chat.turns, chat.preview], async () => {
  const box = scroller.value;
  if (!box) return;
  const follow = box.scrollHeight - box.scrollTop - box.clientHeight < 80;
  await nextTick();
  if (follow || chat.preview) box.scrollTop = box.scrollHeight;
}, { deep: true });
watch(() => settings.aiModel, discardPreview);
// Settings may have been used to fix the problem.
watch(() => state.ui.settingsOpen, isOpen => { if (!isOpen && status.value?.problem) void check(); });

onMounted(() => {
  void check();
  void attempt(async () => { folders.value = await research.folders(); });
  void attempt(async () => { chat.sections = await visibleSections(); });
});
</script>

<template>
  <aside aria-label="Research" class="flex w-[clamp(300px,26vw,410px)] shrink-0 flex-col border-r border-divider bg-toolbar text-[13px] text-surface-fg">
    <header class="flex shrink-0 items-center gap-1" :class="compact ? 'py-1 pl-2' : 'h-9 border-b border-divider px-3'">
      <h2 class="font-semibold">Research</h2>
      <span class="min-w-0 flex-1 truncate text-[11px] text-surface-muted">{{ model }}</span>
      <button class="tool" title="New conversation" aria-label="New conversation" @click="reset">
        <Icon name="add_comment" :size="17" />
      </button>
      <button v-if="!compact" class="tool" title="Close research" aria-label="Close research" @click="$emit('close')">
        <Icon name="close" :size="18" />
      </button>
      <slot />
    </header>

    <div ref="scroller" class="min-h-0 flex-1 overflow-auto p-3">
      <button class="flex w-full items-center gap-1 text-left font-semibold" :aria-expanded="scopeOpen" @click="scopeOpen = !scopeOpen">
        <Icon :name="scopeOpen ? 'expand_more' : 'chevron_right'" :size="16" />
        {{ summary }}
      </button>
      <div v-if="scopeOpen" class="mt-2 flex flex-col gap-2">
        <p class="text-surface-muted">Claude may read only the sections and folders chosen here.</p>
        <SectionPicker use="ai" class="max-h-52 shrink-0" @change="chooseSections" />

        <div class="flex flex-wrap gap-1.5">
          <Btn :aria-expanded="foldersOpen" @click="foldersOpen = !foldersOpen">Folders…</Btn>
          <Btn @click="addSelection">Add selection</Btn>
          <Btn @click="addFile">Add file…</Btn>
          <Btn v-if="state.info?.overleafName" @click="addThread">Add review thread</Btn>
        </div>

        <div v-if="foldersOpen" class="rounded-xl bg-sidebar-hover p-2.5">
          <p v-if="!folders.length" class="text-surface-muted">No folders yet.</p>
          <ul>
            <li v-for="folder in folders" :key="folder.id" class="flex items-center gap-2 py-0.5">
              <label class="flex min-w-0 flex-1 items-center gap-2" :title="folder.path">
                <input type="checkbox" :disabled="!folder.available" :checked="chat.folders.includes(folder.id)"
                  @change="tick(folder.id, ($event.target as HTMLInputElement).checked)" />
                <span class="truncate">{{ folder.name }}</span>
                <span class="shrink-0 text-surface-muted">{{ folder.available ? count(folder.files, "file") : "unavailable" }}</span>
              </label>
              <button class="underline" :aria-label="`Remove folder ${folder.name}`" @click="removeFolder(folder.id)">Remove</button>
            </li>
          </ul>
          <Btn class="mt-2" @click="addFolder">Add folder…</Btn>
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

        <ul v-if="chat.attachments.length" aria-label="Attachments" class="flex flex-col gap-1">
          <li v-for="(item, i) in chat.attachments" :key="i" class="flex items-center gap-2">
            <span class="min-w-0 flex-1 truncate font-mono text-[11px]">{{ item.label }}</span>
            <button class="tool" :aria-label="`Remove ${item.label}`" @click="detach(i)"><Icon name="close" :size="14" /></button>
          </li>
        </ul>
      </div>

      <section v-for="(turn, t) in chat.turns" :key="t" class="mt-4 [overflow-wrap:anywhere]">
        <p class="rounded-xl bg-sidebar-hover p-2.5 font-semibold whitespace-pre-wrap">{{ turn.question }}</p>
        <template v-for="(row, r) in turn.rows" :key="r">
          <p v-if="row.kind === 'text'" class="mt-2 whitespace-pre-wrap">
            <template v-if="row.segments">
              <template v-for="(part, s) in row.segments" :key="s">
                <button v-if="part.cite" class="cite" :disabled="!part.cite.target"
                  :title="part.cite.verified ? 'Open' : 'Claude did not read this'"
                  @click="open(part.cite.target, `${t}:${r}:${s}`)">{{ part.text }}<span v-if="!part.cite.verified" class="text-danger"> (not verified)</span></button>
                <span v-else>{{ part.text }}</span>
              </template>
            </template>
            <template v-else>{{ row.text }}</template>
          </p>
          <button v-else class="mt-1.5 flex w-full items-center gap-1 text-left text-[12px] text-surface-muted"
            :class="{ 'hover:underline': row.target }" :disabled="!row.target" @click="open(row.target, `${t}:${r}:row`)">
            <Icon :name="row.refused ? 'block' : 'description'" :size="14" />
            <span class="min-w-0">{{ row.label }}<span v-if="row.refused" class="text-danger"> · refused</span></span>
          </button>
          <pre v-if="shown?.key.startsWith(`${t}:${r}:`)" tabindex="0" aria-label="Excerpt" class="preview mt-1 max-h-52">{{
            `${shown.excerpt.path}:${shown.excerpt.from}-${shown.excerpt.to}\n${shown.excerpt.lines.join("\n")}` }}</pre>
        </template>
        <p v-if="!turn.done" role="status" class="mt-2 text-surface-muted">Claude is answering…</p>
        <p v-if="turn.failed" role="alert" class="mt-2 text-danger">{{ turn.failed }}</p>
        <p v-if="turn.tokens" class="mt-2 text-[11px] text-surface-muted">
          {{ turn.tokens.input.toLocaleString() }} input and {{ turn.tokens.output.toLocaleString() }} output tokens
        </p>
      </section>

      <p v-if="chat.ended" role="status" class="mt-3 text-danger">{{ chat.ended }} The next question starts a new conversation.</p>

      <div v-if="chat.preview" aria-label="Preview" role="group" class="mt-4 flex flex-col gap-2">
        <h3 class="font-semibold">Instructions</h3>
        <pre tabindex="0" aria-label="Instructions" class="preview max-h-24">{{ chat.preview.instructions }}</pre>
        <h3 class="font-semibold">Text to send</h3>
        <pre tabindex="0" aria-label="Text to send" class="preview max-h-44">{{ chat.preview.input }}</pre>
        <p class="font-semibold">
          Claude may also read: {{ count(chat.preview.sections.length, "section") }}, {{ count(chat.preview.folders.length, "folder") }}
        </p>
        <details v-if="chat.preview.sections.length">
          <summary class="cursor-pointer">Sections</summary>
          <ul class="pl-4"><li v-for="section in chat.preview.sections" :key="section.id">{{ section.title }}</li></ul>
        </details>
        <details v-for="folder in chat.preview.folders" :key="folder.id">
          <summary class="cursor-pointer">{{ folder.name }} · {{ count(folder.files.length, "file") }}</summary>
          <ul class="max-h-40 overflow-y-auto pl-4 font-mono text-[11px]"><li v-for="file in folder.files" :key="file">{{ file }}</li></ul>
        </details>
        <p v-if="chat.preview.withheld" class="text-surface-muted">Some selected sections changed or are only partly included.</p>
        <p class="text-surface-muted">About {{ chat.preview.estimatedTokens.toLocaleString() }} tokens, before anything Claude reads · {{ MODELS[chat.preview.model] }}</p>
        <div class="flex gap-2">
          <Btn variant="primary" @click="send()">Send to Claude</Btn>
          <Btn @click="discardPreview">Cancel</Btn>
        </div>
        <p class="text-[12px] text-surface-muted">Claude Code also adds the date, your account email and a temporary folder name.</p>
      </div>
    </div>

    <footer class="flex shrink-0 flex-col gap-2 border-t border-divider p-3">
      <p v-if="chat.error" role="alert" class="text-danger">{{ chat.error }}</p>
      <template v-if="status?.problem">
        <p role="alert" class="text-danger">{{ status.problem }}</p>
        <div><Btn @click="openSettings">Open Settings</Btn></div>
      </template>
      <template v-else>
        <div class="flex flex-wrap gap-1">
          <button v-for="(text, name) in checks" :key="name" class="rounded-full border border-surface-border px-2 py-0.5 text-[11px] hover:bg-surface-hover" @click="fill(text)">
            {{ name }}
          </button>
        </div>
        <textarea v-model="chat.question" aria-label="Question" rows="3" maxlength="4000" placeholder="Ask about the chosen text and code"
          class="field resize-y" @input="discardPreview" @keydown="keys" />
        <div class="flex items-center gap-2">
          <Btn v-if="chat.running" @click="stop">Stop</Btn>
          <Btn v-else variant="primary" :disabled="!status || !chat.question.trim() || chat.preparing || !!chat.preview" @click="submit">
            {{ goesStraight ? "Send" : "Preview" }}
          </Btn>
          <span class="text-[11px] text-surface-muted">Read only. Images are not sent.</span>
        </div>
      </template>
    </footer>
  </aside>
</template>

<style scoped>
.field { border:1px solid var(--surface-border); border-radius:8px; background:var(--surface); color:var(--surface-fg); padding:4px 8px; }
.preview {
  flex:none; overflow:auto; white-space:pre-wrap; overflow-wrap:anywhere;
  border-radius:10px; padding:8px; background:var(--sidebar-hover); font:11.5px/1.5 Menlo, monospace;
}
.cite { display:inline; text-align:left; text-decoration:underline; font-family:Menlo, monospace; font-size:11.5px; }
.cite:disabled { text-decoration-style:dotted; }
</style>
