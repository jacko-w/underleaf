<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { diffLines } from "diff";
import { errorMessage, ipc, type Backup, type VersionPreview } from "../lib/ipc";
import { authorName } from "../lib/review";
import { cancelAutoCompile, flushSave, notify, openProject, state } from "../lib/store";
import Icon from "./Icon.vue";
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
const index = computed(() => versions.value.findIndex(v => v.created === selected.value?.created));

function versionLabel(v: Backup) {
  const date = new Date(v.created).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "medium" });
  return [date, v.beforeRestore && "Before restore", v.pulled && "Verified Overleaf copy"].filter(Boolean).join(" · ");
}

function chooseVersion(event: Event) {
  const input = event.target as HTMLSelectElement;
  select(versions.value[input.selectedIndex]);
}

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

watch([file, confirming], () => {
  const panel = section.value;
  if (!panel) return;
  const first = panel.querySelector<HTMLElement>("[data-edit]");
  panel.scrollTop = first ? Math.max(0, first.offsetTop - 48) : 0;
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
  <Modal layer own-scroll title="Version history" width="42rem" @close="!busy && emit('close')">
    <div class="flex min-h-0 h-[min(55vh,27rem)] flex-col text-[13px]">
      <div v-if="selected" class="flex items-center gap-1 px-5 py-2">
        <button class="step" aria-label="Older version" :disabled="!!busy || confirming || index >= versions.length - 1" @click="select(versions[index + 1])">
          <Icon name="chevron_left" :size="18" />
        </button>
        <select class="min-w-0 max-w-full truncate rounded-lg bg-transparent px-2 py-1 font-medium hover:bg-sidebar-hover"
          aria-label="Saved version" :disabled="!!busy || confirming" :value="selected.created" @change="chooseVersion">
          <option v-for="v in versions" :key="v.created" :value="v.created">{{ versionLabel(v) }}</option>
        </select>
        <button class="step" aria-label="Newer version" :disabled="!!busy || confirming || index <= 0" @click="select(versions[index - 1])">
          <Icon name="chevron_right" :size="18" />
        </button>
      </div>
      <section ref="section" class="relative min-h-0 flex-1 space-y-3 overflow-y-auto px-5 py-3" tabindex="0" aria-label="Version details">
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
            <div class="flex flex-wrap items-center justify-between gap-2">
              <select v-if="preview.files.length > 1" v-model="path" aria-label="Compare file" class="max-w-full truncate rounded-lg bg-sidebar-hover px-2 py-1">
                <option v-for="f in preview.files" :key="f.path" :value="f.path">{{ f.action }} · {{ f.path }}</option>
              </select>
              <strong v-else-if="file" class="break-all">{{ file.path }}</strong>
              <span class="text-surface-muted">{{ changes.length ? "Changes if restored" : "Files match your working copy" }}</span>
            </div>
            <details v-if="review" class="text-xs">
              <summary class="cursor-pointer text-surface-muted">Saved review · {{ review.comments.length }} {{ review.comments.length === 1 ? "thread" : "threads" }} · {{ review.changes.length }} {{ review.changes.length === 1 ? "tracked change" : "tracked changes" }}</summary>
              <p class="mt-2 text-surface-muted">{{ new Date(review.refreshed).toLocaleString() }}</p>
              <article v-for="thread in review.comments" :key="thread.threadId" class="mt-3 pl-2 [overflow-wrap:anywhere]">
                <p class="text-xs text-surface-muted">{{ thread.path }} · Line {{ thread.line }} · {{ thread.resolved ? "Resolved" : "Open" }}</p>
                <blockquote class="my-2 border-l-2 border-surface-border pl-2 font-mono text-xs">{{ thread.selectedText }}</blockquote>
                <p v-for="m in thread.messages" :key="m.id" class="mt-1 whitespace-pre-wrap"><strong>{{ authorName(m.user) }}</strong> {{ m.content }}</p>
              </article>
              <p v-for="c in review.changes" :key="c.id" class="mt-3 break-words whitespace-pre-wrap">{{ c.path }} · Line {{ c.line }} · <strong>{{ authorName(c.author) }}</strong> {{ c.kind === "insert" ? "inserted" : "deleted" }} “{{ c.text }}”</p>
            </details>
            <p v-if="file && lines && file.action !== 'Unchanged'" class="text-xs text-surface-muted">− Current text &nbsp; + Saved text</p>
            <div v-if="file" class="font-mono text-xs leading-relaxed">
              <template v-if="lines">
                <div v-for="(part, i) in lines" :key="i" :data-edit="part.added || part.removed || undefined" class="flex gap-2"
                  :class="part.added ? 'bg-accent-light' : part.removed ? 'bg-danger-light' : ''">
                  <span class="select-none">{{ part.added ? "+" : part.removed ? "−" : " " }}</span>
                  <span class="min-w-0 whitespace-pre-wrap [overflow-wrap:anywhere]">{{ part.value }}</span>
                </div>
              </template>
              <p v-else class="p-3">Preview unavailable for this binary or large file.</p>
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
        <Btn :disabled="!!busy" @click="load(true)">Save version</Btn>
        <div class="flex-1" />
        <Btn v-if="exported" @click="ipc.revealInFileManager(exported)">Show exported copy</Btn>
        <Btn v-else-if="selected" :disabled="!!busy" @click="exportCopy">Export a copy…</Btn>
        <Btn v-if="changes.length" variant="primary" :disabled="!!busy" @click="confirming = true">Restore…</Btn>
      </template>
    </template>
  </Modal>
</template>

<style scoped>
.step { display:grid; place-items:center; flex:none; width:28px; height:28px; border-radius:50%; }
.step:enabled:hover { background:var(--sidebar-hover); }
.step:disabled { opacity:.35; }
</style>
