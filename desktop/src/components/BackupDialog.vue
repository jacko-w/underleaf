<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { errorMessage, ipc, type Backup } from "../lib/ipc";
import { flushSave, state } from "../lib/store";
import Btn from "./Btn.vue";
import Modal from "./Modal.vue";

defineEmits<{ close: [] }>();
const versions = ref<Backup[]>([]);
const selected = ref<number>();
const version = computed(() => versions.value.find((v) => v.created === selected.value));
const busy = ref(false);
const error = ref("");
const recovered = ref("");

async function load(capture = false) {
  busy.value = true;
  error.value = "";
  try {
    if (capture) {
      await flushSave();
      if (state.conflict || state.saveState !== "saved") throw new Error("Save your edits before backing up.");
    }
    versions.value = await ipc.backups(capture);
    selected.value = versions.value[0]?.created;
    recovered.value = "";
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    busy.value = false;
  }
}

async function restore() {
  if (!version.value) return;
  busy.value = true;
  error.value = "";
  try {
    const parent = await open({ directory: true, title: "Choose where to create the recovered folder" });
    if (typeof parent === "string") recovered.value = await ipc.restoreBackup(version.value.created, parent);
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    busy.value = false;
  }
}

onMounted(() => load());
</script>

<template>
  <Modal title="Local backups" width="38rem" @close="!busy && $emit('close')">
    <div class="space-y-4 p-5 text-[13px]">
      <p class="text-surface-muted">Underleaf checks for changes every five minutes. It keeps the latest 20 versions and the last download on this Mac.</p>
      <p v-if="error" role="alert" class="text-danger">{{ error }}</p>
      <p v-if="busy" role="status">Working…</p>
      <template v-else-if="version">
        <select v-model="selected" aria-label="Backup version" class="w-full rounded border border-surface-border bg-surface p-2" @change="recovered = ''">
          <option v-for="v in versions" :key="v.created" :value="v.created">
            {{ new Date(v.created).toLocaleString() }}{{ v.pulled ? " · Overleaf download" : "" }}
          </option>
        </select>
        <div>
          <p class="mb-2 font-semibold">{{ version.files.length }} files</p>
          <ul class="max-h-40 overflow-auto rounded border border-surface-border p-3 font-mono text-xs">
            <li v-for="file in version.files" :key="file" class="break-all py-0.5">{{ file }}</li>
          </ul>
        </div>
        <p>{{ version.reviewed ? "Review saved " + new Date(version.reviewed).toLocaleString() + " · review.json" : "No review saved with this version." }}</p>
        <p class="text-surface-muted">Restore creates a separate, unlinked project and puts any review history beside it. Your current files stay untouched.</p>
        <p v-if="recovered" role="status" class="break-all">Restored to {{ recovered }}. Open the project subfolder to edit.</p>
      </template>
      <p v-else-if="!error">No backups yet.</p>
    </div>
    <template #footer>
      <Btn :disabled="busy" @click="load(true)">Back up now</Btn>
      <Btn v-if="recovered" variant="primary" @click="ipc.revealInFileManager(recovered)">Show recovered folder</Btn>
      <Btn v-else variant="primary" :disabled="busy || !version" @click="restore">Restore a copy…</Btn>
    </template>
  </Modal>
</template>
