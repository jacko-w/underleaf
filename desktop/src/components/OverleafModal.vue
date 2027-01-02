<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { useHost } from "../lib/host";
import { overleaf, type OverleafError, type OverleafProject } from "../lib/overleaf";
import { openProject } from "../lib/store";
import Btn from "./Btn.vue";
import Icon from "./Icon.vue";
import Panel from "./Panel.vue";

const host = useHost();
const projects = ref<OverleafProject[]>([]);
const selected = ref<OverleafProject>();
const search = ref("");
const progress = ref("");
const error = ref("");
const signedOut = ref(false);
const opening = ref(false);
const list = ref<HTMLElement>();
// Going back returns to the project that was chosen.
watch(selected, async (now, previous) => {
  if (now || !previous) return;
  error.value = "";
  await nextTick();
  list.value?.querySelector<HTMLElement>(`[data-id="${CSS.escape(previous.id)}"]`)?.focus();
});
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
  if (!selected.value || opening.value) return;
  opening.value = true;
  error.value = "";
  try {
    const title = action === "pull" ? "Choose an empty folder for the download" : "Choose your existing project folder";
    const root = await open({ directory: true, title });
    if (typeof root !== "string") return;
    progress.value = action === "pull" ? "Downloading project…" : "Linking folder…";
    await overleaf.checkout(root, selected.value, action);
    await openProject(root);
    host.close();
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
  <Panel title="Open from Overleaf" width="36rem" :back="selected?.name" @back="selected = undefined">
    <template v-if="!selected && !progress && !signedOut && projects.length" #controls>
      <input v-model="search" type="search" aria-label="Search Overleaf projects" placeholder="Search Overleaf projects"
        class="min-w-0 flex-1" />
    </template>
    <div>
      <p v-if="progress" role="status" class="short-note">{{ progress }}</p>
      <p v-if="error" role="alert" class="short-note">{{ error }}</p>
      <template v-if="selected">
        <p class="short-note">Neither option uploads changes.</p>
        <button class="list-row" :disabled="opening" @click="choose('pull')">
          <Icon name="download" :size="19" class="text-surface-muted" />
          <span class="min-w-0">
            <span class="block">Download a copy</span>
            <span class="block text-[12px] text-surface-muted">Into an empty folder</span>
          </span>
        </button>
        <button class="list-row" :disabled="opening" @click="choose('link')">
          <Icon name="link" :size="19" class="text-surface-muted" />
          <span class="min-w-0">
            <span class="block">Link an existing folder</span>
            <span class="block text-[12px] text-surface-muted">Your files stay as they are</span>
          </span>
        </button>
      </template>
      <div v-else-if="!progress && !signedOut && projects.length" ref="list">
        <button v-for="p in filtered" :key="p.id" :data-id="p.id" class="list-row" @click="selected = p">
          <span class="min-w-0 flex-1">
            <span class="block truncate">{{ p.name }}</span>
            <span class="block text-[12px] text-surface-muted">
              {{ p.archived ? "Archived · " : "" }}Updated {{ new Date(p.lastUpdated).toLocaleDateString() }}
            </span>
          </span>
          <Icon name="chevron_right" :size="16" class="shrink-0 text-surface-muted" />
        </button>
        <p v-if="!filtered.length" class="short-note">No matching projects.</p>
      </div>
      <p v-else-if="!progress && !error" class="short-note">No Overleaf projects found.</p>
    </div>
    <template v-if="!progress && (signedOut || (error && !projects.length))" #actions>
      <Btn v-if="signedOut" variant="primary" @click="load(true)">Sign in</Btn>
      <Btn v-else @click="load()">Try again</Btn>
    </template>
  </Panel>
</template>
