<script setup lang="ts">
// One file of the sync, compared.
import { computed, ref } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { documentSync, segments, type Proposal } from "../lib/documentSync";
import { exchange, groupOf, saved, sync } from "../lib/overleafSync";
import { overleaf } from "../lib/overleaf";
import { notify, openProject, state } from "../lib/store";
import Btn from "./Btn.vue";
import SyncConflict from "./SyncConflict.vue";
import SyncDiff from "./SyncDiff.vue";

const props = defineProps<{ proposal: Proposal }>();
const file = computed(() => props.proposal.file);
const group = computed(() => groupOf(props.proposal));
const prose = computed(() => /\.(tex|ltx|md|txt)$/i.test(file.value.path));
/** With changes on both sides there are two comparisons to make. */
const both = computed(() => ["Conflict", "Merge"].includes(props.proposal.label));
const against = ref<"remote" | "local">("remote");
const side = computed(() => both.value ? against.value : group.value === "From Overleaf" ? "local" : "remote");
const stretches = computed(() => segments(props.proposal, side.value));
const conflicts = computed(() => props.proposal.parts.filter(part => part.conflict));
const place = (index: number) => `conflict ${stretches.value.slice(0, index + 1).filter(s => s.part).length} of ${conflicts.value.length}`;
const earlier = computed(() => sync.earlier[file.value.path]);

/** Both keep a separate copy and leave this project alone. */
function copyRemote() {
  return exchange("Saving a separate copy…", async () => {
    const parent = await open({ directory: true, title: "Save the Overleaf copy outside this project" });
    if (typeof parent !== "string") return;
    await documentSync.copy(sync.projectId, file.value.path, parent);
    notify("Saved a separate Overleaf copy", "success");
  });
}
function freshCopy() {
  const root = state.info!.root;
  const name = state.info!.overleafName!;
  return exchange("Downloading a fresh project…", async current => {
    const folder = await open({ directory: true, title: "Choose an empty folder outside this project" });
    if (typeof folder !== "string") return;
    if (folder === root || folder.startsWith(root + "/")) throw new Error("Choose a folder outside this project.");
    await saved();
    if (!current()) return;
    await overleaf.checkout(folder, { id: sync.projectId, name }, "pull");
    if (current()) await openProject(folder);
  });
}
</script>

<template>
  <div class="file">
    <template v-if="file.blocked">
      <p>{{ file.blocked }}</p>
      <div class="panel-actions">
        <Btn :disabled="!!sync.busy" @click="freshCopy">Download a fresh project…</Btn>
        <Btn v-if="file.hasRemote" :disabled="!!sync.busy" @click="copyRemote">Save Overleaf copy…</Btn>
      </div>
    </template>
    <template v-else>
      <div class="about">
        <label><input v-model="proposal.selected" type="checkbox" /> Include in this sync</label>
        <div v-if="both" class="sides" role="group" aria-label="Show changes">
          <button :aria-pressed="side === 'remote'" @click="against = 'remote'">Changes to Overleaf</button>
          <button :aria-pressed="side === 'local'" @click="against = 'local'">Changes to this Mac</button>
        </div>
        <span v-else>{{ group }}</span>
      </div>
      <details v-if="earlier !== undefined" class="earlier">
        <summary>This file changed after you combined it</summary>
        <p>{{ earlier }}</p>
        <div class="panel-actions"><Btn @click="delete sync.earlier[file.path]">Discard</Btn></div>
      </details>
      <template v-for="(s, i) in stretches" :key="i">
        <SyncConflict v-if="s.part" :part="s.part" :label="place(i)" :prose="prose" />
        <SyncDiff v-else :before="s.before" :after="s.after" :before-line="s.beforeLine" :after-line="s.afterLine" :prose="prose"
          :above="i > 0" :below="i < stretches.length - 1" />
      </template>
    </template>
  </div>
</template>

<style scoped>
.file { padding-inline:2px; font-size:13.5px; }
.file > p { padding-inline:10px; }
.about { display:flex; flex-wrap:wrap; align-items:center; justify-content:space-between; gap:4px 12px; margin-bottom:8px; padding-inline:10px; font-size:13px; color:var(--muted-ink); }
.about label { display:flex; align-items:center; gap:8px; color:var(--ink); }
.sides { display:flex; padding:2px; border-radius:16px; background:var(--hover); font-size:12px; }
.sides button { padding:4px 11px; border-radius:14px; }
.sides [aria-pressed=true] { color:var(--ink); background:var(--tile); box-shadow:0 1px 4px #0002; font-weight:550; }
.earlier { margin:0 10px 10px; font-size:13px; }
.earlier p { max-height:240px; margin-top:6px; overflow:auto; white-space:pre-wrap; overflow-wrap:anywhere; user-select:text; -webkit-user-select:text; }
</style>
