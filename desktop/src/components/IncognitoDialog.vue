<script setup lang="ts">
import { computed, ref } from "vue";
import { fullTime, incognito, incognitoLabel, refreshIncognito, release, runRelease } from "../lib/incognito";
import { overleaf, type OverleafError } from "../lib/overleaf";
import { state } from "../lib/state";
import Btn from "./Btn.vue";
import Modal from "./Modal.vue";

// Writes the flags directly: ending the pause can unmount this before an emit would arrive.
function close(review = false) {
  state.ui.incognitoOpen = false;
  state.ui.syncOpen = review;
}
const status = computed(() => state.incognito);
const running = computed(() => status.value?.state === "running" || release.running);
const blocked = computed(() => status.value?.state === "blocked");

/** `datetime-local` wants local time without a zone. */
function localInput(at: number) {
  return new Date(at - new Date(at).getTimezoneOffset() * 60_000).toISOString().slice(0, 16);
}
function nextMorning() {
  const at = new Date();
  if (at.getHours() >= 8) at.setDate(at.getDate() + 1);
  return at.setHours(8, 0, 0, 0);
}

const timed = ref(false);
const when = ref(localInput(status.value?.releaseAt ?? nextMorning()));
const earliest = localInput(Date.now() + 120_000);
const confirming = ref<number>();
const busy = ref(false);
const waiting = ref(false);
const error = ref("");

async function act(task: () => Promise<unknown>) {
  if (busy.value) return false;
  busy.value = true;
  error.value = "";
  const slow = setTimeout(() => (waiting.value = true), 300);
  try {
    await task();
    return true;
  } catch (reason) {
    const problem = reason as OverleafError;
    error.value = problem.kind === "folder" || problem.kind === "setup"
      ? problem.message
      : "Couldn’t change incognito editing.";
    return false;
  } finally {
    await refreshIncognito();
    clearTimeout(slow);
    busy.value = waiting.value = false;
  }
}

function confirm() {
  const at = new Date(when.value).getTime();
  if (!(at >= Date.now() + 60_000)) {
    error.value = "Choose a time at least a minute from now.";
    return;
  }
  error.value = "";
  confirming.value = at;
}

async function start(releaseAt: number | null) {
  if (await act(() => incognito.set(releaseAt))) close();
  else confirming.value = undefined;
}

async function sendNow() {
  if (!(await act(() => incognito.releaseNow()))) return;
  close();
  void runRelease();
}

async function turnOff(review = false) {
  if (await act(() => incognito.end())) close(review);
}

async function signIn() {
  if (await act(() => overleaf.signIn())) void runRelease();
}
</script>

<template>
  <Modal layer title="Incognito editing" width="28rem" @close="!busy && close()">
    <div class="space-y-3 px-5 py-4 text-[13px]">
      <p v-if="waiting" role="status">Waiting for the current sync to finish…</p>
      <p v-if="error" role="alert" class="rounded bg-warning-light p-3">{{ error }}</p>

      <template v-if="confirming">
        <p>Sync at <strong>{{ fullTime(confirming) }}</strong></p>
        <p>This sends all pending edits to existing documents once, including later edits. New files, figures and conflicts wait for your review. Saves, compiling and history continue.</p>
        <p class="text-surface-muted">Underleaf needs to be running with this project open. Otherwise the sync waits.</p>
      </template>

      <template v-else-if="!status">
        <p>Keep this project on your Mac: nothing is sent to or fetched from Overleaf. Saves, compiling and history continue.</p>
        <label class="flex items-center gap-2">
          <input v-model="timed" type="radio" name="incognito" :value="false" /> Until I turn it off
        </label>
        <label class="flex items-center gap-2">
          <input v-model="timed" type="radio" name="incognito" :value="true" /> Sync at…
        </label>
        <input v-if="timed" v-model="when" type="datetime-local" :min="earliest" aria-label="Sync time" class="field" />
      </template>

      <template v-else>
        <p role="status" class="font-semibold">{{ incognitoLabel(status) }}</p>
        <p v-if="blocked" role="alert" class="rounded bg-warning-light p-3">{{ status.reason }}</p>
        <p v-else-if="running">Syncing with Overleaf…</p>
        <p v-else-if="status.state === 'overdue'">The sync is due. Underleaf retries while this project is open.</p>
        <p v-else-if="status.releaseAt">Syncs at {{ fullTime(status.releaseAt) }}.</p>
        <p v-else>Nothing is sent to or fetched from Overleaf.</p>
        <p v-if="status.elsewhere" class="text-surface-muted">Turned on in another folder of this Overleaf project.</p>
        <div v-if="!running" class="flex flex-wrap items-center gap-2">
          <input v-model="when" type="datetime-local" :min="earliest" aria-label="Sync time" class="field flex-1" />
          <Btn :disabled="busy" @click="confirm">{{ status.releaseAt ? "Reschedule" : "Schedule" }}</Btn>
          <Btn v-if="status.releaseAt && !blocked" :disabled="busy" @click="act(() => incognito.set(null))">Cancel timer</Btn>
        </div>
        <p class="text-surface-muted">Turn off sends nothing.</p>
      </template>
    </div>
    <template #footer>
      <template v-if="confirming">
        <Btn :disabled="busy" @click="confirming = undefined">Back</Btn>
        <Btn variant="primary" :disabled="busy" @click="start(confirming)">Confirm schedule</Btn>
      </template>
      <template v-else-if="!status">
        <Btn :disabled="busy" @click="close()">Cancel</Btn>
        <Btn variant="primary" :disabled="busy" @click="timed ? confirm() : start(null)">{{ timed ? "Continue" : "Turn on" }}</Btn>
      </template>
      <template v-else>
        <Btn v-if="status.state === 'overdue' && release.error?.kind === 'signInRequired'" :disabled="busy" @click="signIn">Sign in</Btn>
        <Btn :disabled="busy || running" @click="turnOff()">Turn off</Btn>
        <Btn v-if="blocked" variant="primary" :disabled="busy" @click="turnOff(true)">Turn off and review…</Btn>
        <Btn v-else-if="!status.elsewhere" variant="primary" :disabled="busy || running" @click="sendNow">Turn off and sync</Btn>
      </template>
    </template>
  </Modal>
</template>

<style scoped>
input[type="radio"] { accent-color:var(--action-ink, var(--ol-green)); }
.field { border-radius:12px; background:var(--sidebar-hover); padding:6px 10px; }
</style>
