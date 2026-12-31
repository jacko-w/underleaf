<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { overleaf, type OverleafError, type OverleafProject } from "../lib/overleaf";
import { openProject } from "../lib/store";
import Btn from "./Btn.vue";
import Modal from "./Modal.vue";

const emit = defineEmits<{ close: [] }>();
const projects = ref<OverleafProject[]>([]);
const selected = ref<OverleafProject>();
const search = ref("");
const progress = ref("");
const error = ref("");
const signedOut = ref(false);
const opening = ref(false);
const filtered = computed(() =>
  projects.value.filter((p) => p.name.toLowerCase().includes(search.value.trim().toLowerCase())),
);

function showError(reason: OverleafError) {
  signedOut.value = reason.kind === "signInRequired";
  if (signedOut.value) error.value = "Sign in to Overleaf to see your projects.";
  else if ("message" in reason) error.value = reason.message;
  else if (reason.kind === "incognito") error.value = "This project is local only. Turn off incognito editing first.";
  else if (reason.kind === "timeout") error.value = "Overleaf took too long to respond. Try again.";
  else error.value = "Couldn’t open the Overleaf project. Check your connection and try again.";
}

async function load(signIn = false) {
  progress.value = signIn ? "Finish signing in in your browser…" : "Loading your projects…";
  error.value = "";
  try {
    if (signIn) await overleaf.signIn();
    projects.value = (await overleaf.projects()).filter((p) => !p.trashed);
    selected.value = undefined;
    signedOut.value = false;
  } catch (reason) {
    showError(reason as OverleafError);
  } finally {
    progress.value = "";
  }
}

async function choose(action: "pull" | "link") {
  if (!selected.value) return;
  opening.value = true;
  error.value = "";
  try {
    const title = action === "pull" ? "Choose an empty folder for the download" : "Choose your existing project folder";
    const root = await open({ directory: true, title });
    if (typeof root !== "string") return;
    progress.value = action === "pull" ? "Downloading project…" : "Linking folder…";
    await overleaf.checkout(root, selected.value, action);
    await openProject(root);
    emit("close");
  } catch (reason) {
    showError(reason as OverleafError);
  } finally {
    opening.value = false;
    progress.value = "";
  }
}

onMounted(() => load());
</script>

<template>
  <Modal title="Open from Overleaf" width="36rem" @close="!opening && emit('close')">
    <div class="space-y-4 p-5 text-[14px]">
      <p v-if="progress" role="status">{{ progress }}</p>
      <p v-if="error" role="alert">{{ error }}</p>
      <template v-if="!progress && !signedOut && projects.length">
        <input
          v-model="search"
          @input="selected = undefined"
          type="search"
          aria-label="Search Overleaf projects"
          placeholder="Search Overleaf projects"
          class="w-full rounded-xl bg-sidebar-hover px-3 py-2 focus:outline-1"
        />
        <div class="max-h-56 overflow-auto">
          <button
            v-for="p in filtered"
            :key="p.id"
            class="flex w-full items-center justify-between gap-3 rounded-xl px-3 py-2.5 text-left"
            :class="selected?.id === p.id ? 'bg-sidebar-selected text-sidebar-selected-fg' : 'hover:bg-surface-hover'"
            :aria-pressed="selected?.id === p.id"
            @click="selected = p"
          >
            <span class="truncate">{{ p.name }}{{ p.archived ? ' (archived)' : '' }}</span>
            <span class="shrink-0 text-surface-muted text-[12px]">Updated {{ new Date(p.lastUpdated).toLocaleDateString() }}</span>
          </button>
          <p v-if="!filtered.length" class="p-3">No matching projects.</p>
        </div>
        <p class="text-surface-muted">Download a copy into an empty folder, or link an existing copy on your Mac. Linking leaves your documents untouched. Neither option uploads changes.</p>
      </template>
      <p v-else-if="!progress && !error">No Overleaf projects found.</p>
    </div>
    <template #footer>
      <Btn v-if="signedOut" :disabled="!!progress" @click="load(true)">Sign in</Btn>
      <Btn v-else-if="error && !projects.length" @click="load()">Try again</Btn>
      <template v-else-if="projects.length">
        <Btn :disabled="!selected || opening" @click="choose('link')">Link existing folder…</Btn>
        <Btn variant="primary" :disabled="!selected || opening" @click="choose('pull')">Download…</Btn>
      </template>
    </template>
  </Modal>
</template>
