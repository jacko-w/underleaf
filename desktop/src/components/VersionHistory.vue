<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { diffLines } from "diff";
import { errorMessage, ipc, type Backup, type VersionPreview } from "../lib/ipc";
import { authorName } from "../lib/review";
import { cancelAutoCompile, flushSave, notify, openProject, state } from "../lib/store";
import Btn from "./Btn.vue";
import Modal from "./Modal.vue";

const emit = defineEmits<{ close: [] }>();
const versions = ref<Backup[]>([]);
const selected = ref<Backup>();
const preview = ref<VersionPreview>();
const path = ref("");
const busy = ref("");
const error = ref("");
const exported = ref("");
const confirming = ref(false);
const section = ref<HTMLElement>();
watch(confirming, () => section.value?.scrollTo(0, 0));
const changes = computed(() => preview.value?.files.filter(f => f.action !== "Unchanged") ?? []);
const removed = computed(() => changes.value.filter(f => f.action === "Remove"));
const review = computed(() => preview.value?.review);
const file = computed(() => preview.value?.files.find(f => f.path === path.value));
const lines = computed(() => {
  const f = file.value;
  if (!f || f.current === null || f.saved === null) return;
  if (f.action === "Unchanged") return [{ value: f.saved, added: false, removed: false }];
  return diffLines(f.current, f.saved, { timeout: 150 });
});

const comparison = ref<HTMLElement>();
watch(file, () => {
  const panel = comparison.value;
  const first = panel?.querySelector<HTMLElement>("[data-edit]");
  if (panel && first) panel.scrollTop = Math.max(0, first.offsetTop - 48);
}, { flush: "post" });

async function saved() {
  await flushSave();
  if (state.conflict || state.saveState !== "saved") throw new Error("Resolve unsaved edits before continuing.");
}

async function select(version: Backup) {
  selected.value = version;
  preview.value = undefined;
  confirming.value = false;
  exported.value = "";
  error.value = "";
  busy.value = "Comparing files…";
  try {
    preview.value = await ipc.previewVersion(version.created);
    path.value = changes.value[0]?.path ?? preview.value.files[0]?.path ?? "";
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    busy.value = "";
  }
}

async function load(capture = false) {
  busy.value = "Reading history…";
  error.value = "";
  try {
    await saved();
    versions.value = await ipc.backups(capture);
    if (versions.value.length) await select(versions.value[0]);
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    busy.value = "";
  }
}

async function exportCopy() {
  if (!selected.value) return;
  busy.value = "Exporting…";
  try {
    const parent = await open({ directory: true, title: "Choose where to export this version" });
    if (typeof parent === "string") exported.value = await ipc.exportBackup(selected.value.created, parent);
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    busy.value = "";
  }
}

async function restore() {
  if (!selected.value || !preview.value || !state.info) return;
  const root = state.info.root;
  busy.value = "Saving current work and restoring…";
  try {
    await saved();
    cancelAutoCompile();
    await ipc.restoreVersion(selected.value.created, preview.value.digest);
    await openProject(root);
    notify("Version restored locally. Your previous work is in Version history.", "success");
    emit("close");
  } catch (e) {
    error.value = errorMessage(e);
    confirming.value = false;
  } finally {
    busy.value = "";
  }
}

onMounted(() => load());
</script>

<template>
  <Modal layer title="Version history" width="64rem" @close="!busy && emit('close')">
    <div class="flex h-[min(56vh,34rem)] text-[13px]">
      <aside class="w-52 shrink-0 overflow-y-auto border-r border-surface-border bg-toolbar p-2">
        <button v-for="v in versions" :key="v.created" :disabled="!!busy || confirming"
          class="mb-1 block w-full rounded px-3 py-2.5 text-left"
          :class="selected?.created === v.created ? 'bg-sidebar-selected text-sidebar-selected-fg' : 'hover:bg-surface-hover'"
          :aria-pressed="selected?.created === v.created" @click="select(v)">
          <span class="block font-semibold">{{ new Date(v.created).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' }) }}</span>
          <span class="tabular-nums">{{ new Date(v.created).toLocaleTimeString() }}</span>
          <span v-if="v.beforeRestore" class="block text-xs">Before restore</span>
          <span v-if="v.pulled" class="block text-xs">Verified Overleaf copy</span>
        </button>
      </aside>
      <section ref="section" :key="selected?.created" class="min-w-0 flex-1 space-y-4 overflow-y-auto p-5">
        <p v-if="error" role="alert" class="text-danger">{{ error }}</p>
        <p v-if="busy" role="status">{{ busy }}</p>
        <template v-else-if="preview">
          <div v-if="confirming" class="space-y-3">
            <h3 class="text-base font-semibold">Restore this version on your Mac?</h3>
            <p>Your current work will be saved in version history first. Overleaf and its comments will stay unchanged.</p>
            <p v-if="removed.length" class="font-semibold text-danger">{{ removed.length }} {{ removed.length === 1 ? "file" : "files" }} will be removed from the working project.</p>
            <ul>
              <li v-for="f in changes" :key="f.path" class="break-all py-1"><strong>{{ f.action }}</strong> · {{ f.path }}</li>
            </ul>
          </div>
          <template v-else>
            <div class="flex items-center justify-between gap-3">
              <h3 class="font-semibold">{{ changes.length ? "Changes if restored" : "Files match your working copy" }}</h3>
              <span class="text-xs text-surface-muted">{{ changes.length }} of {{ preview.files.length }} files differ</span>
            </div>
            <select v-if="file" v-model="path" aria-label="Compare file" class="w-full rounded border border-surface-border bg-surface p-2">
              <option v-for="f in preview.files" :key="f.path" :value="f.path">{{ f.action }} · {{ f.path }}</option>
            </select>
            <div v-if="file" :key="path" ref="comparison" class="relative max-h-52 overflow-auto rounded border border-surface-border font-mono text-xs">
              <template v-if="lines">
                <div v-for="(part, i) in lines" :key="i" :data-edit="part.added || part.removed || undefined" class="flex gap-2 px-3 py-1"
                  :class="part.added ? 'bg-accent-light' : part.removed ? 'bg-danger-light' : ''">
                  <span class="select-none">{{ part.added ? "+" : part.removed ? "−" : " " }}</span>
                  <span class="min-w-0 whitespace-pre-wrap [overflow-wrap:anywhere]">{{ part.value }}</span>
                </div>
              </template>
              <p v-else class="p-3">Preview unavailable for this binary or large file.</p>
            </div>
            <p v-if="file && lines && file.action !== 'Unchanged'" class="text-xs text-surface-muted">− Current text &nbsp; + Saved text</p>
            <div class="border-t border-surface-border pt-4">
              <h3 class="font-semibold">Saved review</h3>
              <p v-if="!review" class="mt-1 text-surface-muted">No review saved with this version.</p>
              <template v-else>
                <p class="mt-1 text-xs text-surface-muted">{{ new Date(review.refreshed).toLocaleString() }} · {{ review.comments.length }} {{ review.comments.length === 1 ? "thread" : "threads" }} · {{ review.changes.length }} {{ review.changes.length === 1 ? "tracked change" : "tracked changes" }}</p>
                <article v-for="thread in review.comments" :key="thread.threadId" class="mt-3 rounded border border-surface-border p-3 [overflow-wrap:anywhere]">
                  <p class="text-xs text-surface-muted">{{ thread.path }} · Line {{ thread.line }} · {{ thread.resolved ? "Resolved" : "Open" }}</p>
                  <blockquote class="my-2 border-l-2 border-accent pl-2 font-mono text-xs">{{ thread.selectedText }}</blockquote>
                  <p v-for="m in thread.messages" :key="m.id" class="mt-1 whitespace-pre-wrap"><strong>{{ authorName(m.user) }}</strong> {{ m.content }}</p>
                </article>
                <p v-for="c in review.changes" :key="c.id" class="mt-3 break-words whitespace-pre-wrap">{{ c.path }} · Line {{ c.line }} · <strong>{{ authorName(c.author) }}</strong> {{ c.kind === "insert" ? "inserted" : "deleted" }} “{{ c.text }}”</p>
              </template>
            </div>
          </template>
        </template>
        <p v-else-if="!error">No saved versions yet.</p>
      </section>
    </div>
    <template #footer>
      <template v-if="confirming">
        <Btn :disabled="!!busy" @click="confirming = false">Cancel</Btn>
        <Btn variant="primary" :disabled="!!busy" @click="restore">Confirm restore</Btn>
      </template>
      <template v-else>
        <Btn :disabled="!!busy" @click="load(true)">Save version now</Btn>
        <div class="flex-1" />
        <Btn v-if="exported" @click="ipc.revealInFileManager(exported)">Show exported copy</Btn>
        <Btn v-else :disabled="!!busy || !selected" @click="exportCopy">Export a copy…</Btn>
        <Btn variant="primary" :disabled="!!busy || !changes.length" @click="confirming = true">Restore this version</Btn>
      </template>
    </template>
  </Modal>
</template>
