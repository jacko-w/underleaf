<script setup lang="ts">
// Whether the author's own Claude Code can be used. Checking it sends no prompt.
import { computed, onMounted, ref } from "vue";
import { ai, MODELS, type AiStatus } from "../lib/ai";
import { errorMessage } from "../lib/ipc";
import { settings } from "../lib/settings";
import Btn from "./Btn.vue";
import SettingRow from "./SettingRow.vue";

const status = ref<AiStatus>();
const failed = ref("");
const checking = ref(false);
const limits = computed(() => [
  { label: "5-hour limit", window: status.value?.fiveHour },
  { label: "Weekly limit", window: status.value?.sevenDay },
].flatMap(({ label, window }) => window ? [{ label, ...window }] : []));

async function check() {
  checking.value = true;
  failed.value = "";
  status.value = undefined;
  try {
    status.value = await ai.status();
  } catch (error) {
    failed.value = errorMessage(error);
  } finally {
    checking.value = false;
  }
}
onMounted(check);
</script>

<template>
  <div>
    <p v-if="checking" role="status" class="py-3 text-[13px] text-surface-muted">Checking Claude Code…</p>
    <template v-else-if="status">
      <p v-if="status.problem" role="alert" class="py-2 text-[13px] text-danger">{{ status.problem }}</p>
      <SettingRow label="Claude Code">
        <span class="text-[13px]">{{ status.found ? `Version ${status.version}` : "Not found" }}</span>
      </SettingRow>
      <SettingRow v-if="status.found" label="Signed in">
        <span class="text-[13px]">{{ status.signedIn ? "Yes" : "No" }}</span>
      </SettingRow>
      <SettingRow v-if="status.plan" label="Plan"><span class="text-[13px] capitalize">{{ status.plan }}</span></SettingRow>
      <SettingRow v-for="limit in limits" :key="limit.label" :label="limit.label"
        :hint="limit.resetsAt ? `Resets ${new Date(limit.resetsAt).toLocaleString()}` : undefined">
        <span class="flex items-center gap-2 text-[12px]">
          <progress class="w-24" max="100" :value="limit.used" :aria-label="limit.label" />
          {{ Math.round(limit.used) }}% used
        </span>
      </SettingRow>
    </template>
    <p v-if="failed" role="alert" class="py-2 text-[13px] text-danger">{{ failed }}</p>
    <SettingRow label="Model">
      <select v-model="settings.aiModel" class="rounded-lg bg-sidebar-hover px-2 py-1.5 text-[13px] text-surface-fg">
        <option v-for="(label, id) in MODELS" :key="id" :value="id">{{ label }}</option>
      </select>
    </SettingRow>
    <Btn :disabled="checking" @click="check">Check again</Btn>
    <p class="py-3 text-[12px] text-surface-muted">
      Text is sent to Claude only when you click Send. It uses your Claude plan.
    </p>
  </div>
</template>
