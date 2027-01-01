<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import SyncDiff from "./SyncDiff.vue";
import Icon from "./Icon.vue";
import { documentSync, propose, result, sameInputs, type Draft, type Proposal } from "../lib/documentSync";
import { useHost } from "../lib/host";
import { overleaf, type OverleafError } from "../lib/overleaf";
import { diagnostic } from "../lib/review";
import { cancelAutoCompile, flushSave, notify, openProject, reloadSyncedFiles, state } from "../lib/store";
import Panel from "./Panel.vue";
import Btn from "./Btn.vue";

const host = useHost();
const root = state.info!.root;
const draft = ref<Draft>();
const previous = ref<Proposal[]>([]);
const active = ref(0);
const ready = ref(false);
const busy = ref("");
const error = ref("");
const report = ref("");
const expired = ref(false);
const persisted = ref(false);
const confirming = ref(false);
const files = computed(() => draft.value?.proposals ?? []);
const current = computed(() => files.value[active.value]);
const selected = computed(() => files.value.filter(p => p.selected && !p.file.blocked));
const resolved = computed(() => selected.value.length > 0 && selected.value.every(p => result(p) !== null));
const conflicts = computed(() => current.value?.parts.filter(p => p.conflict) ?? []);
const saved = computed(() => previous.value.find(p => p.file.path === current.value?.file.path));
const finalText = computed(() => current.value ? result(current.value) : null);
const comparison = ref<"local" | "remote">("remote");
const browsing = ref(false);
const panel = ref<InstanceType<typeof Panel>>();
watch([active, browsing, confirming], () => panel.value?.scroller?.scrollTo(0, 0), { flush: "post" });
/** Text side by side needs the wide measure, a list does not. */
const comparing = computed(() => !!current.value && !browsing.value && !confirming.value);

function direction(p: Proposal) {
  if (p.label === "Push") return "Send to Overleaf";
  if (p.label === "Pull") return "Update this Mac";
  if (p.label === "Conflict" && result(p) !== null) return "Resolved";
  return p.label;
}

function show(index: number) {
  browsing.value = false;
  active.value = index;
  comparison.value = files.value[index]?.label === "Pull" || files.value[index]?.label === "Download" ? "local" : "remote";
}

async function copyReport() {
  await navigator.clipboard.writeText(report.value);
  notify("Diagnostic report copied", "success");
}

function failure(reason: unknown): string {
  const problem = reason as OverleafError;
  if (problem.kind === "syncInterrupted") {
    return "Verified " + problem.completed + " of " + selected.value.length + " files. " + failure(problem.reason);
  }
  expired.value = problem.kind === "signInRequired";
  if (problem.kind === "invalidResponse") report.value = diagnostic(problem);
  if (expired.value) return "Sign in to Overleaf and compare again.";
  if (problem.kind === "folder" || problem.kind === "setup") return problem.message;
  if (problem.kind === "incognito") return "This project is local only until incognito editing ends.";
  if (problem.kind === "failed" && problem.code === 5) return "The remote document changed. Compare again.";
  if (problem instanceof Error) return problem.message;
  return "Couldn’t verify the Overleaf files. Check the connection and compare again.";
}

async function prepare() {
  await flushSave();
  if (state.info?.root !== root || state.saveState !== "saved" || state.conflict) {
    throw new Error("Resolve unsaved edits before syncing.");
  }
}

async function compare() {
  ready.value = confirming.value = false;
  busy.value = "Comparing with Overleaf…";
  error.value = report.value = "";
  try {
    await prepare();
    if (expired.value) await overleaf.signIn();
    expired.value = false;
    const fresh = await documentSync.compare();
    const old = draft.value?.projectId === fresh.projectId ? files.value : [];
    const proposals = fresh.files.map(file => {
      const match = old.find(p => sameInputs(p.file, file));
      return match ? { ...match, file } : propose(file);
    });
    for (const p of old) {
      if (p.label === "Conflict" && !fresh.files.some(f => sameInputs(p.file, f))) previous.value.unshift(p);
    }
    draft.value = { projectId: fresh.projectId, proposals };
    show(0);
    ready.value = true;
  } catch (reason) {
    error.value = failure(reason);
  } finally {
    busy.value = "";
  }
}

async function discardDraft() {
  await documentSync.saveDraft(null);
  persisted.value = false;
  previous.value = [];
  draft.value = undefined;
  await compare();
}

// Anything can take this panel's place, so a resolution is kept whichever way it closes.
let settled = false;
let closed = false;
onBeforeUnmount(() => {
  closed = true;
  if (settled || busy.value || !draft.value || !files.value.some(p => p.parts.some(part => part.conflict && part.text !== null))) return;
  documentSync.saveDraft(draft.value)
    .then(() => notify("Resolution saved on this Mac", "success"))
    .catch(() => notify("Couldn’t save the resolution on this Mac.", "error"));
});

async function keepDraft() {
  if (!draft.value || busy.value) return;
  busy.value = "Saving draft…";
  try {
    await documentSync.saveDraft(draft.value);
    notify("Resolution saved on this Mac", "success");
    settled = true;
    host.close();
  } catch {
    error.value = "Couldn’t save the resolution. Keep this window open or copy the text.";
  } finally {
    busy.value = "";
  }
}

async function apply() {
  if (!ready.value || !resolved.value || !draft.value || busy.value) return;
  const edits = selected.value.map(p => ({ file: p.file, text: result(p)! }));
  busy.value = "Checking both copies and syncing…";
  error.value = "";
  ready.value = confirming.value = false;
  try {
    await prepare();
    cancelAutoCompile();
    if (files.value.some(p => p.label === "Conflict")) {
      await documentSync.saveDraft(draft.value);
      persisted.value = true;
    }
    await documentSync.apply(draft.value.projectId, edits);
    const remaining = files.value.filter(p => !p.selected);
    await documentSync.saveDraft(remaining.some(p => p.label === "Conflict")
      ? { projectId: draft.value.projectId, proposals: remaining } : null);
    notify("Verified " + edits.length + (edits.length === 1 ? " synced file" : " synced files"), "success");
    settled = true;
    host.close();
  } catch (reason) {
    error.value = failure(reason);
    if ((reason as OverleafError).kind === "syncInterrupted") error.value += " The last write may have reached Overleaf. Compare before retrying.";
    // The panel may have been closed meanwhile, and this must still be seen.
    if (closed) notify(error.value, "error");
  } finally {
    if (state.info?.root === root) await reloadSyncedFiles(edits.map(e => e.file.path));
    busy.value = "";
  }
}

async function freshCopy() {
  if (!draft.value || !state.info?.overleafName) return;
  const id = draft.value.projectId;
  const name = state.info.overleafName;
  busy.value = "Downloading a fresh project…";
  try {
    const folder = await open({ directory: true, title: "Choose an empty folder outside this project" });
    if (typeof folder !== "string") return;
    if (folder === root || folder.startsWith(root + "/")) throw new Error("Choose a separate folder.");
    await prepare();
    await overleaf.checkout(folder, { id, name }, "pull");
    await openProject(folder);
    host.close();
  } catch (reason) {
    error.value = failure(reason);
  } finally {
    busy.value = "";
  }
}

async function copyRemote(path: string) {
  if (!draft.value) return;
  busy.value = "Saving a separate copy…";
  try {
    const parent = await open({ directory: true, title: "Save the Overleaf copy outside this project" });
    if (typeof parent !== "string") return;
    await documentSync.copy(draft.value.projectId, path, parent);
    notify("Saved a separate Overleaf copy", "success");
  } catch (reason) {
    error.value = failure(reason);
  } finally {
    busy.value = "";
  }
}

onMounted(async () => {
  try {
    const data = await documentSync.loadDraft();
    if (data) {
      persisted.value = true;
      draft.value = JSON.parse(data);
      show(Math.max(0, files.value.findIndex(p => p.label === "Conflict")));
      return;
    }
  } catch {
    notify("Couldn’t open the saved resolution.", "error");
  }
  await compare();
});
</script>

<template>
  <Panel ref="panel" title="Sync with Overleaf" width="42rem" :reading="comparing"
    :back="confirming ? 'Confirm sync' : browsing ? 'Files' : undefined" @back="confirming = browsing = false">
    <div class="space-y-3 text-[13px]">
      <div class="flex items-center justify-between gap-2 text-surface-muted">
        <span class="truncate">{{ state.info?.overleafName }}</span>
        <button v-if="files.length > 1 && !busy && !confirming && !browsing" class="flex shrink-0 items-center gap-1 font-medium text-surface-fg"
          @click="browsing = true">
          {{ selected.length + " of " + files.length + " files selected" }}
          <Icon name="chevron_right" :size="17" />
        </button>
      </div>
      <p v-if="busy" role="status">{{ busy }}</p>
      <p v-if="error" role="alert" class="rounded bg-warning-light p-3">
        {{ error }}
        <button v-if="report" class="underline" @click="copyReport">Copy diagnostic report</button>
      </p>
      <template v-if="draft && !busy">
        <p v-if="!ready" class="text-surface-muted">Local draft · Compare again before sending changes.</p>
        <div v-if="confirming" class="space-y-3">
          <p>Save a local version, then apply the following changes. Edits sent to Overleaf will be visible to collaborators.</p>
          <p v-for="p in selected" :key="p.file.path" class="break-all">
            <strong>{{ p.file.remote === result(p) ? "Update this Mac" : p.file.local === result(p) ? "Update Overleaf" : "Update both copies" }}</strong> · {{ p.file.path }}
          </p>
          <p class="text-surface-muted">Unchecked files stay untouched. No files will be deleted.</p>
        </div>
        <p v-else-if="!files.length" role="status">No differences found in the files checked by olcli.</p>
        <div v-else-if="browsing">
          <div v-for="(p, i) in files" :key="p.file.path" class="flex items-center gap-3 rounded-xl px-2 hover:bg-sidebar-hover"
            :class="{ 'bg-sidebar-selected': i === active }">
            <input v-model="p.selected" type="checkbox" :disabled="!!p.file.blocked" :aria-label="'Sync ' + p.file.path" />
            <button class="flex min-w-0 flex-1 items-center justify-between gap-2 py-2.5 text-left" @click="show(i)">
              <span class="break-all font-medium">{{ p.file.path }}</span>
              <span class="shrink-0 text-xs text-surface-muted">{{ direction(p) }}</span>
            </button>
          </div>
        </div>
        <section v-else-if="current" :key="active" class="space-y-4">
          <div class="flex items-center gap-2">
            <label class="flex min-w-0 flex-1 items-center gap-2">
              <input v-model="current.selected" type="checkbox" :disabled="!!current.file.blocked" :aria-label="'Sync ' + current.file.path" />
              <strong class="truncate" :title="current.file.path">{{ current.file.path }}</strong>
            </label>
            <span class="text-xs text-surface-muted">{{ direction(current) }}</span>
            <template v-if="files.length > 1">
              <button aria-label="Previous file" :disabled="!active" class="step" @click="show(active - 1)"><Icon name="chevron_left" /></button>
              <button aria-label="Next file" :disabled="active === files.length - 1" class="step" @click="show(active + 1)"><Icon name="chevron_right" /></button>
            </template>
          </div>
          <template v-if="current.file.blocked">
            <p>{{ current.file.blocked }}</p>
            <Btn @click="freshCopy">Download a fresh project…</Btn>
            <Btn v-if="current.file.hasRemote" @click="copyRemote(current.file.path)">Save Overleaf copy…</Btn>
          </template>
          <template v-else>
            <details v-if="saved" class="rounded bg-warning-light p-3">
              <summary>Inputs changed. View the previous draft before resolving again.</summary>
              <pre class="whitespace-pre-wrap">{{ saved.parts.map(p => p.text ?? "[unresolved]").join("") }}</pre>
            </details>
            <p v-if="current.label === 'Merge'">Both copies changed in different places. Review the combined text below.</p>
            <p v-if="!current.selected">Tick this file to include it in the sync.</p>
            <article v-for="(part, n) in conflicts" :key="n" class="space-y-3 pb-3">
              <h3 class="font-semibold">Conflict {{ n + 1 }} of {{ conflicts.length }}</h3>
              <details>
                <summary class="cursor-pointer text-surface-muted">Common version</summary>
                <pre>{{ part.conflict!.base || "(empty)" }}</pre>
              </details>
              <div v-for="side in (['local', 'remote'] as const)" :key="side">
                <button class="flex items-center gap-1 font-medium text-accent hover:underline"
                  :aria-pressed="part.text === part.conflict![side]" @click="part.text = part.conflict![side]">
                  {{ side === "local" ? "Use this Mac’s copy" : "Use Overleaf’s copy" }}
                  <Icon v-if="part.text === part.conflict![side]" name="check" :size="16" />
                </button>
                <pre>{{ part.conflict![side] || "(empty)" }}</pre>
              </div>
              <label class="block font-medium">Final text
                <textarea v-model="part.text" class="mt-1 w-full font-mono font-normal" rows="3"
                  :aria-label="'Resolution ' + (n + 1)" placeholder="Choose a copy above or type a resolution." />
              </label>
            </article>
            <template v-if="finalText !== null">
              <div class="flex flex-wrap items-center gap-3 text-xs text-surface-muted">
                <span>Compare final text with</span>
                <button v-for="side in (['remote', 'local'] as const)" :key="side" :aria-pressed="comparison === side"
                  class="baseline" @click="comparison = side">{{ side === "remote" ? "Overleaf" : "This Mac" }}</button>
              </div>
              <SyncDiff :key="comparison" :before="current.file[comparison] ?? ''" :after="finalText" />
            </template>
          </template>
        </section>
      </template>
    </div>
    <template #actions>
      <template v-if="!confirming">
        <Btn v-if="persisted" :disabled="!!busy" @click="discardDraft">Discard draft</Btn>
        <Btn v-if="files.some(p => p.label === 'Conflict')" :disabled="!!busy" @click="keepDraft">Save draft and close</Btn>
        <Btn :disabled="!!busy" @click="compare">{{ expired ? "Sign in and compare" : "Compare again" }}</Btn>
        <Btn variant="primary" :disabled="!!busy || !ready || !resolved" @click="confirming = true">Review sync</Btn>
      </template>
      <Btn v-else variant="primary" :disabled="!!busy" @click="apply">Confirm sync</Btn>
    </template>
  </Panel>
</template>

<style scoped>
input { accent-color:var(--action-ink, var(--ol-green)); }
.step { display:grid; place-items:center; width:26px; height:26px; border-radius:8px; }
.step:enabled:hover { background:var(--sidebar-hover); }
.step:disabled { opacity:.3; }
.baseline[aria-pressed=true] { color:var(--surface-fg); font-weight:600; text-decoration:underline; text-underline-offset:4px; }
pre { margin-top:5px; white-space:pre-wrap; overflow-wrap:anywhere; font-size:12px; }
</style>
