<script setup lang="ts">
// What differs from Overleaf, file by file, and the one button that sends it. The state is in
// lib/overleafSync.ts, so it waits here while another tool has this side.
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { isOpen } from "../lib/desk";
import { useHost } from "../lib/host";
import {
  choices, chosen, compare, groupOf, groups, noteOf, openSync, review, send, settled, sync, type Choice,
} from "../lib/overleafSync";
import { notify, state } from "../lib/state";
import Btn from "./Btn.vue";
import Decision from "./Decision.vue";
import Icon from "./Icon.vue";
import IncognitoStep from "./IncognitoStep.vue";
import Panel from "./Panel.vue";
import SyncFile from "./SyncFile.vue";

const host = useHost();
const panel = ref<InstanceType<typeof Panel>>();
const paused = computed(() => !!state.incognito);
const shown = computed(() => paused.value ? undefined : sync.files.find(p => p.file.path === sync.open));
const name = (path: string) => path.split("/").pop()!;
const folder = (path: string) => path.split("/").slice(0, -1).join("/");
const sections = computed(() => groups.map(title => ({ title, files: sync.files.filter(p => groupOf(p) === title) })).filter(s => s.files.length));
const count = computed(() => chosen.value.length);

onMounted(openSync);
// Turning Incognito off carries on here. Turning it on withdraws what was being confirmed.
watch(paused, now => {
  confirming.value = undefined;
  // A panel that is closing is still here for a moment, and has nothing left to compare.
  if (!now && isOpen("sync")) void openSync();
});

async function leave() {
  const path = sync.open;
  sync.open = null;
  await nextTick();
  panel.value?.scroller?.querySelector<HTMLElement>(`[data-path="${CSS.escape(path ?? "")}"]`)?.focus({ preventScroll: true });
}

// Steps through the differences of a long file.
const changes = ref(0);
watch([shown, () => sync.busy], async () => {
  await nextTick();
  changes.value = panel.value?.scroller?.querySelectorAll("[data-change]").length ?? 0;
}, { flush: "post" });
function step(by: 1 | -1) {
  const scroller = panel.value!.scroller!;
  const edge = scroller.getBoundingClientRect().top + 70;
  const tops = [...scroller.querySelectorAll<HTMLElement>("[data-change]")].map(el => el.getBoundingClientRect().top - edge);
  const next = by > 0 ? tops.find(top => top > 4) : tops.findLast(top => top < -4);
  if (next !== undefined) scroller.scrollTop += next;
}

const confirming = ref<Choice[]>();
async function ask() {
  if (await review()) confirming.value = choices();
}
const going = computed(() => [
  { title: "To Overleaf", files: confirming.value!.filter(c => c.toOverleaf) },
  { title: "To this Mac", files: confirming.value!.filter(c => c.toMac) },
].filter(way => way.files.length));
function confirm() {
  const files = confirming.value!;
  confirming.value = undefined;
  void send(files);
}

async function copyReport() {
  await navigator.clipboard.writeText(sync.problem!.report!);
  notify("Diagnostic report copied", "success");
}
</script>

<template>
  <Panel ref="panel" title="Sync with Overleaf" width="42rem" :reading="!!shown" :back="shown && name(shown.file.path)" @back="leave">
    <template v-if="!paused" #controls>
      <span class="flex-1" data-tauri-drag-region />
      <span v-if="sync.busy" role="status" class="busy">{{ sync.busy }}</span>
      <template v-else-if="shown && changes > 1">
        <button class="round" title="Previous difference" aria-label="Previous difference" @click="step(-1)"><Icon name="keyboard_arrow_up" :size="20" /></button>
        <button class="round" title="Next difference" aria-label="Next difference" @click="step(1)"><Icon name="keyboard_arrow_down" :size="20" /></button>
      </template>
      <button v-else-if="!shown && sync.ready" class="round" title="Compare again" aria-label="Compare again" @click="compare()"><Icon name="refresh" :size="18" /></button>
    </template>

    <div v-if="sync.problem && !paused" role="alert" class="problem">
      <p>{{ sync.problem.message }}</p>
      <div class="panel-actions">
        <Btn v-if="sync.problem.report" @click="copyReport">Copy report</Btn>
        <Btn v-if="sync.problem.kind === 'signIn'" variant="primary" @click="compare(true)">Sign in</Btn>
        <Btn v-else @click="compare()">Try again</Btn>
      </div>
    </div>
    <p v-if="sync.notice && !paused" role="alert" class="problem">{{ sync.notice }}</p>

    <IncognitoStep v-if="state.incognito" :status="state.incognito" @leave="host.close()" />
    <SyncFile v-else-if="shown" :key="shown.file.path" :proposal="shown" />
    <div v-else class="list">
      <p v-if="sync.ready && !sync.files.length" role="status" class="done">Up to date</p>
      <section v-for="group in sections" :key="group.title" :aria-label="group.title">
        <h3>{{ group.title }}</h3>
        <div v-for="p in group.files" :key="p.file.path" class="row" :class="{ out: !p.selected }">
          <input v-if="!p.file.blocked" v-model="p.selected" type="checkbox" :aria-label="'Sync ' + p.file.path" />
          <Icon v-else name="block" :size="15" class="skip" />
          <button :data-path="p.file.path" :title="p.file.path" @click="sync.open = p.file.path">
            <span class="name">
              <span>{{ name(p.file.path) }}</span>
              <small v-if="folder(p.file.path)">{{ folder(p.file.path) }}</small>
            </span>
            <small>{{ noteOf(p) }}</small>
            <Icon name="chevron_right" :size="17" />
          </button>
        </div>
      </section>
    </div>

    <template v-if="!paused && !shown && sections.length && sync.problem?.kind !== 'signIn'" #actions>
      <Btn variant="primary" :disabled="!!sync.busy || !sync.ready || !settled" @click="ask">
        {{ count ? `Sync ${count} ${count === 1 ? "file" : "files"}` : "Sync" }}
      </Btn>
    </template>
  </Panel>

  <Decision v-if="confirming" :title="`Sync “${state.info?.overleafName}”?`" :width="420" @close="confirming = undefined">
    <div v-for="way in going" :key="way.title" class="way">
      <h3>{{ way.title }}</h3>
      <ul>
        <li v-for="c in way.files" :key="c.file.path">{{ c.file.path }}<small v-if="(way.title === 'To Overleaf' ? c.file.remote : c.file.local) === null"> New file</small></li>
      </ul>
    </div>
    <template #actions>
      <Btn autofocus @click="confirming = undefined">Cancel</Btn>
      <Btn variant="primary" @click="confirm">{{ confirming.some(c => c.toOverleaf) ? "Sync with Overleaf" : "Update this Mac" }}</Btn>
    </template>
  </Decision>
</template>

<style scoped>
.list { font-size:14px; }
.list section + section { margin-top:20px; }
h3 { padding-inline:10px; font-size:12.5px; font-weight:500; color:var(--muted-ink); }
.list h3 { margin-bottom:4px; }
.row { display:flex; align-items:center; gap:2px; padding-left:10px; border-radius:12px; }
.row:hover { background:var(--hover); }
.row input { flex:none; }
.skip { margin-inline:-1px; color:var(--muted-ink); }
.row button { display:flex; flex:1; min-width:0; min-height:40px; align-items:center; gap:8px; padding:6px 8px 6px 9px; border-radius:12px; text-align:left; }
.name { flex:1; min-width:0; }
.name > * { display:block; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
small { flex:none; font-size:12px; color:var(--muted-ink); }
.row.out .name { color:var(--muted-ink); }
.done { padding-inline:10px; }
.problem { margin-bottom:18px; padding-inline:10px; font-size:13.5px; }
.problem .panel-actions { margin-top:8px; }
.busy { overflow:hidden; padding-right:6px; text-overflow:ellipsis; white-space:nowrap; font-size:12.5px; color:var(--muted-ink); }
.round { display:grid; flex:none; width:30px; height:30px; place-items:center; border-radius:50%; color:var(--muted-ink); }
.round:hover { color:var(--ink); background:var(--hover); }
.way { margin-top:16px; }
.way h3 { padding:0; }
.way ul { max-height:26vh; overflow:auto; }
.way li { overflow-wrap:anywhere; padding-block:2px; }
</style>
