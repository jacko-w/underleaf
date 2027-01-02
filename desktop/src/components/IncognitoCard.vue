<script setup lang="ts">
// Turns Incognito on and off. Everything longer is a step of the Sync panel.
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { change, changeIncognito, elapsed, fullTime, incognito } from "../lib/incognito";
import { openTool } from "../lib/desk";
import { useHost } from "../lib/host";
import { notify, state } from "../lib/state";
import Btn from "./Btn.vue";
import Panel from "./Panel.vue";

const host = useHost();
const status = computed(() => state.incognito);
const now = ref(Date.now());
let clock: ReturnType<typeof setInterval>;
let closed = false;
onMounted(() => {
  change.error = "";
  clock = setInterval(() => (now.value = Date.now()), 20_000);
});
onBeforeUnmount(() => {
  closed = true;
  clearInterval(clock);
});

async function set(on: boolean) {
  if (await changeIncognito(() => on ? incognito.set(null) : incognito.end())) host.close();
  else if (closed && change.error) notify(change.error, "error");
}
function more() {
  host.close();
  openTool("sync");
}
</script>

<template>
  <Panel title="Incognito" width="24rem">
    <p v-if="!status">Keeps this project on your Mac: nothing goes to or comes from Overleaf until you turn it off.</p>
    <template v-else>
      <p>On for {{ elapsed(status.since, now) }}. Nothing goes to or comes from Overleaf.</p>
      <p v-if="status.state === 'running'" role="status">The scheduled sync is running.</p>
      <p v-else-if="status.state === 'blocked'" role="alert">The scheduled sync stopped and needs you.</p>
      <p v-else-if="status.state === 'overdue'">The scheduled sync is late.</p>
      <p v-else-if="status.releaseAt">One sync on {{ fullTime(status.releaseAt) }}.</p>
    </template>
    <p v-if="change.waiting" role="status">Waiting for the current sync to finish…</p>
    <p v-if="change.error" role="alert" class="text-danger">{{ change.error }}</p>
    <template #actions>
      <Btn v-if="!status" variant="primary" :disabled="change.busy" @click="set(true)">Turn on</Btn>
      <template v-else>
        <Btn @click="more">{{ status.releaseAt ? "Review…" : "Schedule…" }}</Btn>
        <Btn variant="primary" :disabled="change.busy || status.state === 'running'" title="Sends nothing" @click="set(false)">Turn off</Btn>
      </template>
    </template>
  </Panel>
</template>

<style scoped>
p + p { margin-top:6px; }
</style>
