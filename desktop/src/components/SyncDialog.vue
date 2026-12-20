<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { diffLines } from "diff";
import { documentSync, propose, result, sameInputs, type Draft, type Proposal } from "../lib/documentSync";
import { overleaf, type OverleafError } from "../lib/overleaf";
import { diagnostic } from "../lib/review";
import { cancelAutoCompile, flushSave, notify, openProject, reloadSyncedFiles, state } from "../lib/store";
import Modal from "./Modal.vue";
import Btn from "./Btn.vue";

const emit = defineEmits<{ close: [] }>();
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
const changes = computed(() => {
  const p = current.value;
  if (!p || finalText.value === null) return;
  const before = p.file[comparison.value] ?? "";
  return diffLines(before, finalText.value, { timeout: 200 });
});

function show(index: number) {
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

async function keepDraft() {
  if (!draft.value) return;
  try {
    await documentSync.saveDraft(draft.value);
    notify("Resolution saved on this Mac", "success");
    emit("close");
  } catch {
    error.value = "Couldn’t save the resolution. Keep this window open or copy the text.";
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
    emit("close");
  } catch (reason) {
    error.value = failure(reason);
    if ((reason as OverleafError).kind === "syncInterrupted") error.value += " The last write may have reached Overleaf. Compare before retrying.";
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
    emit("close");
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
  <Modal layer title="Sync with Overleaf" width="62rem" @close="!busy && emit('close')">
    <div class="space-y-3 px-5 py-4 text-[13px]">
      <p class="font-semibold">{{ state.info?.overleafName }}</p>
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
        <div v-else class="flex h-[min(50vh,31rem)] overflow-hidden rounded border border-surface-border">
          <aside class="w-56 shrink-0 overflow-auto border-r border-surface-border bg-toolbar p-2">
            <div v-for="(p, i) in files" :key="p.file.path" class="mb-1 flex items-center gap-2 rounded px-2"
              :class="i === active ? 'bg-sidebar-selected text-sidebar-selected-fg' : 'hover:bg-surface-hover'">
              <input v-model="p.selected" type="checkbox" :disabled="!!p.file.blocked" :aria-label="'Sync ' + p.file.path" />
              <button class="min-w-0 flex-1 py-2 text-left" @click="show(i)">
                <span class="block break-all font-semibold">{{ p.file.path }}</span>
                <span class="text-xs">{{ p.label === "Push" ? "Send to Overleaf" : p.label === "Pull" ? "Update this Mac" : p.label }}{{ p.label === "Conflict" && result(p) !== null ? " · resolved" : "" }}</span>
              </button>
            </div>
          </aside>
          <section v-if="current" :key="active" class="min-w-0 flex-1 space-y-3 overflow-auto p-4">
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
              <article v-for="(part, n) in conflicts" :key="n" class="space-y-2 border-b border-surface-border pb-4">
                <h3 class="font-semibold">Conflict {{ n + 1 }} of {{ conflicts.length }}</h3>
                <p class="text-surface-muted">Common version</p>
                <pre class="whitespace-pre-wrap break-words">{{ part.conflict!.base || "(empty)" }}</pre>
                <div class="grid grid-cols-2 gap-2">
                  <div v-for="side in (['local', 'remote'] as const)" :key="side" class="min-w-0 rounded border border-surface-border p-2">
                    <button class="mb-2 font-semibold underline" @click="part.text = part.conflict![side]">{{ side === "local" ? "Use local" : "Use Overleaf" }}</button>
                    <pre class="whitespace-pre-wrap break-words">{{ part.conflict![side] || "(empty)" }}</pre>
                  </div>
                </div>
                <textarea v-model="part.text" class="w-full rounded border border-surface-border bg-surface p-2 font-mono" rows="3"
                  :aria-label="'Resolution ' + (n + 1)" placeholder="Choose either version above or type a resolution." />
              </article>
              <template v-if="finalText !== null">
                <div class="flex flex-wrap items-center gap-2">
                  <h3 class="mr-auto font-semibold">Final text compared with</h3>
                  <select v-model="comparison" aria-label="Compare final text with" class="rounded border border-surface-border bg-surface p-1">
                    <option value="remote">Overleaf</option><option value="local">This Mac</option>
                  </select>
                </div>
                <div class="font-mono text-xs">
                  <template v-if="changes">
                    <div v-for="(change, i) in changes" :key="i" class="flex gap-2 px-2 py-1"
                      :class="change.added ? 'bg-accent-light' : change.removed ? 'bg-danger-light' : ''">
                      <span>{{ change.added ? "+" : change.removed ? "−" : " " }}</span>
                      <span class="min-w-0 whitespace-pre-wrap [overflow-wrap:anywhere]">{{ change.value }}</span>
                    </div>
                  </template>
                  <pre v-else class="whitespace-pre-wrap break-words">{{ finalText }}</pre>
                </div>
              </template>
            </template>
          </section>
        </div>
      </template>
    </div>
    <template #footer>
      <Btn :disabled="!!busy" @click="confirming ? confirming = false : emit('close')">{{ confirming ? "Back" : "Close" }}</Btn>
      <template v-if="!confirming">
        <Btn v-if="persisted" :disabled="!!busy" @click="discardDraft">Discard draft</Btn>
        <Btn v-if="files.some(p => p.label === 'Conflict')" :disabled="!!busy" @click="keepDraft">Save draft and close</Btn>
        <div class="flex-1" />
        <Btn :disabled="!!busy" @click="compare">{{ expired ? "Sign in and compare" : "Compare again" }}</Btn>
        <Btn variant="primary" :disabled="!!busy || !ready || !resolved" @click="confirming = true">Review sync</Btn>
      </template>
      <Btn v-else variant="primary" :disabled="!!busy" @click="apply">Confirm sync</Btn>
    </template>
  </Modal>
</template>
