<script setup lang="ts">
// Saved versions by day. One opens as a comparison with the files as they are now, which can be
// restored after a decision that says what will change. Nothing here touches Overleaf.
import { computed, onMounted, ref, watch } from "vue";
import { open as pickFolder } from "@tauri-apps/plugin-dialog";
import { useDraft } from "../lib/drafts";
import { useHost } from "../lib/host";
import { errorMessage, ipc, type Backup, type VersionPreview } from "../lib/ipc";
import { authorName } from "../lib/review";
import { cancelAutoCompile, flushSave, notify, openProject, state } from "../lib/store";
import Btn from "./Btn.vue";
import Decision from "./Decision.vue";
import Dropdown from "./Dropdown.vue";
import Icon from "./Icon.vue";
import MenuItem from "./MenuItem.vue";
import SyncDiff from "./SyncDiff.vue";
import Panel from "./Panel.vue";

const host = useHost();
const panel = ref<InstanceType<typeof Panel>>();
const versions = ref<Backup[]>();
/** Kept while another tool has the side. The comparison itself is made again on return. */
const chosen = useDraft<number | null>("history:version", () => null);
const path = useDraft("history:path", () => "");
const preview = ref<VersionPreview>();
const comments = ref(false);
const confirming = ref(false);
const busy = ref("");
const error = ref("");
const said = ref("");
const exported = ref("");

// What went wrong is said at the top, and the button that asked may be pressed from far below it.
watch(error, why => { if (why) panel.value?.scroller?.scrollTo({ top: 0 }); });

const version = computed(() => versions.value?.find(v => v.created === chosen.value));
const changes = computed(() => preview.value?.files.filter(f => f.action !== "Unchanged") ?? []);
const file = computed(() => changes.value.find(f => f.path === path.value) ?? changes.value[0]);
const removes = computed(() => changes.value.some(f => f.action === "Remove"));
const review = computed(() => preview.value?.review);

const clock = (time: number) => new Date(time).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
/** `brief` is for the Back row, which also holds the way to restore. */
function day(time: number, brief = false) {
  const date = new Date(time);
  const today = new Date();
  if (date.toDateString() === today.toDateString()) return "Today";
  if (date.toDateString() === new Date(today.getTime() - 864e5).toDateString()) return "Yesterday";
  const year = date.getFullYear() === today.getFullYear() ? undefined : "numeric";
  return date.toLocaleDateString(undefined, brief ? { day: "numeric", month: "short", year }
    : { weekday: "long", day: "numeric", month: "long", year });
}
/** A version in a sentence: "today at 02:12". */
const when = (time: number) => `${day(time).replace(/^(Today|Yesterday)$/, word => word.toLowerCase())} at ${clock(time)}`;
const days = computed(() => {
  const out: { name: string; versions: Backup[] }[] = [];
  for (const v of versions.value ?? []) {
    const name = day(v.created);
    if (out.at(-1)?.name !== name) out.push({ name, versions: [] });
    out.at(-1)!.versions.push(v);
  }
  return out;
});

/** What a version changed, a line for each kind of change. */
function what(v: Backup) {
  if (!v.changes) return [`${v.files.length} ${v.files.length === 1 ? "file" : "files"}`];
  if (!v.changes.length) return [v.reviewed ? "Comments updated" : "No file changes"];
  return (["Edited", "Added", "Removed"] as const).flatMap(action => {
    const names = v.changes!.filter(c => c.action === action).map(c => c.path.split("/").pop()!);
    if (!names.length) return [];
    return [`${action} ${names.length > 2 ? `${names[0]} and ${names.length - 1} more` : names.join(" and ")}`];
  });
}
const SINCE = { Replace: "Changed", Add: "Deleted since", Remove: "New since", Unchanged: "" };
const WILL = { Replace: "Replaces", Add: "Brings back", Remove: "Removes", Unchanged: "" };

async function saved() {
  await flushSave();
  if (state.conflict || state.saveState !== "saved") throw new Error("Resolve unsaved edits before continuing.");
}

async function attempt(label: string, work: () => Promise<void>) {
  busy.value = label;
  error.value = "";
  said.value = "";
  try {
    await work();
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    busy.value = "";
  }
}

async function compare() {
  const id = chosen.value;
  if (id === null) return;
  preview.value = undefined;
  const next = await ipc.previewVersion(id);
  if (chosen.value === id) preview.value = next;
}

function choose(v: Backup) {
  chosen.value = v.created;
  path.value = "";
  comments.value = false;
  exported.value = "";
  void attempt("Comparing…", compare);
}

function back() {
  if (comments.value) comments.value = false;
  else {
    chosen.value = null;
    preview.value = undefined;
    error.value = "";
  }
}

const load = () => attempt("Reading history…", async () => {
  await saved();
  versions.value = await ipc.backups(false);
  if (!version.value) chosen.value = null;
  else await compare();
});

const capture = () => attempt("Saving…", async () => {
  await saved();
  const latest = versions.value?.[0]?.created;
  versions.value = await ipc.backups(true);
  said.value = versions.value[0]?.created === latest ? "Nothing new since the last version." : "Version saved.";
});

const exportCopy = () => attempt("Exporting…", async () => {
  const id = chosen.value;
  const parent = await pickFolder({ directory: true, title: "Choose where to export this version" });
  if (typeof parent === "string" && id !== null) exported.value = await ipc.exportBackup(id, parent);
});

async function restore() {
  confirming.value = false;
  const id = chosen.value;
  const digest = preview.value?.digest;
  const root = state.info?.root;
  if (id === null || !digest || !root) return;
  await attempt("Saving your work and restoring…", async () => {
    await saved();
    cancelAutoCompile();
    await ipc.restoreVersion(id, digest);
    chosen.value = null;
    await openProject(root);
    notify("Version restored on this Mac. Your earlier work is in Version history.", "success");
    host.close();
  });
  // Whatever changed in the meantime, the next look is at the files as they are.
  if (error.value && chosen.value !== null) {
    const why = error.value;
    await attempt("Comparing…", compare);
    error.value = why;
  }
}

onMounted(load);
</script>

<template>
  <Panel ref="panel" title="Version history" width="42rem" :reading="!!version"
    :back="version ? (comments ? 'Saved comments' : `${day(version.created, true)}, ${clock(version.created)}`) : undefined" @back="back">
    <template #controls>
      <button v-if="!version" class="bar-button ml-auto" :disabled="!!busy" @click="capture">Save version</button>
      <template v-else-if="preview && !comments">
        <span class="flex-1" data-tauri-drag-region />
        <Dropdown label="Version actions" :width="210">
          <template #trigger="{ toggle, open }">
            <button class="bar-tool" title="Version actions" aria-haspopup="menu" :aria-expanded="open" @click="toggle">
              <Icon name="more_horiz" :size="18" />
            </button>
          </template>
          <MenuItem v-if="exported" icon="folder_open" @select="ipc.revealInFileManager(exported)">Show exported copy</MenuItem>
          <MenuItem v-else icon="download" :disabled="!!busy" @select="exportCopy">Export a copy…</MenuItem>
        </Dropdown>
        <Btn v-if="changes.length" variant="primary" class="shrink-0" :disabled="!!busy" @click="confirming = true">Restore…</Btn>
      </template>
    </template>

    <div class="text-[13px]">
      <p v-if="error" role="alert" class="note text-danger">{{ error }}</p>
      <p v-if="busy || said" role="status" class="note">{{ busy || said }}</p>

      <template v-if="!version">
        <section v-for="group in days" :key="group.name" :aria-label="group.name" class="not-first:mt-5">
          <h3 class="group-label">{{ group.name }}</h3>
          <button v-for="v in group.versions" :key="v.created" class="tile version" @click="choose(v)">
            <span class="flex flex-wrap items-center gap-x-2">
              <b class="tabular-nums">{{ clock(v.created) }}</b>
              <span v-if="v.beforeRestore" class="tag">Before restore</span>
              <span v-if="v.pulled" class="tag">From Overleaf</span>
            </span>
            <span v-for="line in what(v)" :key="line" class="mt-0.5 block text-surface-muted">{{ line }}</span>
          </button>
        </section>
        <p v-if="versions && !versions.length" class="note">No saved versions yet.</p>
      </template>

      <template v-else-if="comments && review">
        <article v-for="thread in review.comments" :key="thread.threadId" class="tile">
          <p class="text-[12px] text-surface-muted">{{ thread.path }} · line {{ thread.line }} · {{ thread.resolved ? "Resolved" : "Open" }}</p>
          <p v-if="thread.selectedText" class="quote">“{{ thread.selectedText }}”</p>
          <p v-for="m in thread.messages" :key="m.id" class="mt-1.5 whitespace-pre-wrap"><strong>{{ authorName(m.user) }}</strong> {{ m.content }}</p>
        </article>
        <article v-for="c in review.changes" :key="c.id" class="tile">
          <p class="text-[12px] text-surface-muted">{{ c.path }} · line {{ c.line }}</p>
          <p class="mt-1 whitespace-pre-wrap"><strong>{{ authorName(c.author) }}</strong> {{ c.kind === "insert" ? "inserted" : "deleted" }} “{{ c.text }}”</p>
        </article>
        <p class="note">Saved {{ day(review.refreshed) }}, {{ clock(review.refreshed) }}</p>
      </template>

      <template v-else>
        <template v-if="preview">
          <p v-if="!file" class="note">This version matches your files now.</p>
          <template v-else>
            <ul aria-label="Files" class="files">
              <li v-for="f in changes" :key="f.path">
                <button :aria-pressed="f.path === file.path" @click="path = f.path">
                  <span class="min-w-0 flex-1 truncate" :title="f.path">{{ f.path }}</span>
                  <span class="shrink-0 text-[12px] text-surface-muted">{{ SINCE[f.action] }}</span>
                </button>
              </li>
            </ul>
            <p class="mx-1 mt-3 mb-2 flex gap-3 text-[12px] text-surface-muted">
              <span><span class="key removed">−</span> Your file now</span>
              <span><span class="key added">+</span> This version</span>
            </p>
            <div v-if="file.current !== null && file.saved !== null" class="sheet">
              <SyncDiff :key="`${version.created} ${file.path}`" :before="file.current" :after="file.saved" />
            </div>
            <p v-else class="note">No preview for this kind of file.</p>
          </template>
          <button v-if="review" class="add-row mt-3 ml-1" @click="comments = true">
            Saved comments · {{ review.comments.length + review.changes.length }}
          </button>
        </template>
      </template>
    </div>

    <Decision v-if="confirming && version" :title="`Restore the version from ${when(version.created)}?`" @close="confirming = false">
      <ul aria-label="What will change" class="mt-3 max-h-[36vh] overflow-auto">
        <li v-for="f in changes" :key="f.path" class="break-all py-0.5" :class="{ 'text-danger': f.action === 'Remove' }">
          {{ WILL[f.action] }} <strong>{{ f.path }}</strong>
        </li>
      </ul>
      <p class="mt-3">Your files as they are now are saved to history first. Overleaf and its comments don’t change.</p>
      <template #actions>
        <Btn autofocus @click="confirming = false">Cancel</Btn>
        <Btn :variant="removes ? 'danger' : 'primary'" @click="restore">Restore</Btn>
      </template>
    </Decision>
  </Panel>
</template>

<style scoped>
.bar-button { padding-inline:10px; white-space:nowrap; }
.bar-button:disabled { opacity:.5; }
.note { margin:0 4px 12px; color:var(--muted-ink, var(--surface-muted)); }
.tag { padding:0 7px; border-radius:9px; font-size:11.5px; font-weight:550; color:var(--action-ink); background:var(--selected); }
.files { max-height:11rem; overflow:auto; padding:2px; }
.files button { display:flex; width:100%; align-items:center; gap:8px; padding:6px 10px; border-radius:10px; text-align:left; }
.files button:hover { background:var(--hover); }
.files button[aria-pressed=true] { background:var(--selected); font-weight:600; }
.sheet { padding:8px 4px; border-radius:14px; background:var(--tile); }
.key { display:inline-block; width:15px; border-radius:4px; text-align:center; font-weight:700; }
.key.removed { color:var(--bad); background:color-mix(in srgb, #c23b2e 13%, transparent); }
.key.added { color:var(--action-ink); background:color-mix(in srgb, #138654 15%, transparent); }
.quote { width:fit-content; max-width:100%; margin-top:6px; padding:1px 5px; border-radius:4px; background:var(--mark); font-size:12.5px; }
</style>
