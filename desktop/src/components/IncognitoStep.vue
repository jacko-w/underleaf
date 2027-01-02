<script setup lang="ts">
// The Sync panel while the project is local only: when it ends, and what became of a schedule.
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import {
  change, changeIncognito, elapsed, fullTime, incognito, release, runRelease, scheduleQuestion, type IncognitoStatus,
} from "../lib/incognito";
import { overleaf } from "../lib/overleaf";
import { decide } from "../lib/overlay";
import { notify, state } from "../lib/state";
import Btn from "./Btn.vue";

const props = defineProps<{ status: IncognitoStatus }>();
/** Turning it off without a sync is the end of it, so the panel goes first and compares nothing. */
const emit = defineEmits<{ leave: [] }>();

const running = computed(() => props.status.state === "running" || release.running);
const overdue = computed(() => props.status.state === "overdue" && !running.value);

const now = ref(Date.now());
let clock: ReturnType<typeof setInterval>;
onMounted(() => (clock = setInterval(() => (now.value = Date.now()), 20_000)));
onBeforeUnmount(() => clearInterval(clock));

/** `datetime-local` wants local time without a zone. */
function localInput(at: number) {
  return new Date(at - new Date(at).getTimezoneOffset() * 60_000).toISOString().slice(0, 16);
}
function nextMorning() {
  const at = new Date();
  if (at.getHours() >= 8) at.setDate(at.getDate() + 1);
  return at.setHours(8, 0, 0, 0);
}
const when = ref(localInput(Math.max(props.status.releaseAt ?? 0, nextMorning())));
const earliest = localInput(Date.now() + 120_000);
const problem = ref("");

async function schedule() {
  problem.value = "";
  const at = new Date(when.value).getTime();
  if (!(at >= Date.now() + 60_000)) {
    problem.value = "Choose a time at least a minute from now.";
    return;
  }
  const project = state.info?.root;
  if (!(await decide(scheduleQuestion(at, state.info?.overleafName ?? state.displayName)))) return;
  if (state.info?.root !== project || !state.incognito) return;
  await changeIncognito(() => incognito.set(at));
}
async function turnOff(andSync: boolean) {
  if (!andSync) emit("leave");
  if (!(await changeIncognito(() => incognito.end())) && !andSync) notify(change.error, "error");
}
async function signIn() {
  if (await changeIncognito(() => overleaf.signIn())) void runRelease();
}
</script>

<template>
  <div class="incognito">
    <h3>Local only</h3>
    <p>On for {{ elapsed(status.since, now) }}. Nothing is sent to or read from Overleaf.</p>
    <p v-if="status.elsewhere" class="muted">Turned on in another folder of this Overleaf project.</p>
    <p v-if="change.waiting" role="status" class="muted">Waiting for the current sync to finish…</p>
    <p v-if="change.error || problem" role="alert" class="bad">{{ change.error || problem }}</p>

    <p v-if="running" role="status">Syncing with Overleaf…</p>
    <template v-else>
      <h3>{{ status.state === "blocked" ? "The scheduled sync stopped" : overdue ? "The scheduled sync is late" : status.releaseAt ? "One sync is scheduled" : "Sync once at" }}</h3>
      <p v-if="status.state === 'blocked'" role="alert">{{ status.reason }}</p>
      <template v-else-if="overdue">
        <p v-if="release.error?.kind === 'signInRequired'" role="alert">Your Overleaf session has ended. Sign in and it carries on.</p>
        <p v-else role="status">It was due {{ fullTime(status.releaseAt!) }}. Underleaf keeps trying while this project is open.</p>
      </template>
      <p v-else-if="status.releaseAt">{{ fullTime(status.releaseAt) }}</p>

      <form class="when" @submit.prevent="schedule">
        <input v-model="when" type="datetime-local" :min="earliest" aria-label="Sync time" />
        <Btn type="submit" :disabled="change.busy">{{ status.releaseAt && status.state !== "blocked" ? "Change…" : "Schedule…" }}</Btn>
      </form>
      <div v-if="status.releaseAt" class="panel-actions near">
        <Btn :disabled="change.busy" @click="changeIncognito(() => incognito.set(null))">Cancel schedule</Btn>
        <Btn v-if="overdue && release.error?.kind === 'signInRequired'" :disabled="change.busy" @click="signIn">Sign in</Btn>
        <Btn v-else-if="overdue" :disabled="change.busy" @click="runRelease()">Try again</Btn>
      </div>

      <div class="panel-actions end">
        <Btn :disabled="change.busy" title="Sends nothing" @click="turnOff(false)">Turn off</Btn>
        <Btn variant="primary" :disabled="change.busy" @click="turnOff(true)">Turn off and sync…</Btn>
      </div>
    </template>
  </div>
</template>

<style scoped>
.incognito { padding-inline:10px; font-size:13.5px; }
h3 { margin-top:22px; font-weight:600; }
h3:first-child { margin-top:0; }
p { margin-top:4px; }
.muted { color:var(--muted-ink); }
.bad { color:var(--bad); }
.when { display:flex; align-items:center; gap:4px; margin-top:10px; }
.when input { flex:1; min-width:0; font-size:13px; }
.near { margin-top:4px; }
.end { margin-top:26px; }
</style>
