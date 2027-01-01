<script setup lang="ts">
// Which tool, model and effort an AI request goes to, beside each AI input. Only the author
// changes it.
import { computed, onMounted } from "vue";
import {
  CHAT_ONLY_ELSEWHERE, choiceLabel, EFFORTS, loadProviders, PROVIDERS, providers, sameChoice, withModel,
  type Choice, type Place, type ProviderInfo,
} from "../lib/providers";
import Dropdown from "./Dropdown.vue";
import Icon from "./Icon.vue";
import MenuItem from "./MenuItem.vue";
import MenuSection from "./MenuSection.vue";

const props = defineProps<{ choice: Choice; place: Place; disabled?: boolean }>();
const emit = defineEmits<{ choose: [choice: Choice] }>();

const installed = computed(() => providers.list?.filter(p => p.installed) ?? []);
const label = computed(() => choiceLabel(providers.list, props.choice));
const efforts = computed(() => installed.value
  .find(p => p.provider === props.choice.provider)?.models
  .find(m => m.id === props.choice.model)?.efforts ?? []);

function unavailable(info: ProviderInfo) {
  if (props.place === "research" && !info.chat) return CHAT_ONLY_ELSEWHERE;
  return info.problem ?? "";
}

/** Picking what is already chosen changes nothing, so a preview stays. */
function choose(next: Choice) {
  if (!sameChoice(next, props.choice)) emit("choose", next);
}

onMounted(() => void loadProviders());
</script>

<template>
  <Dropdown label="AI provider" :width="260">
    <template #trigger="{ toggle }">
      <button type="button" class="picker" title="Provider, model and effort" :disabled="disabled" @click="toggle">
        <span class="truncate">{{ label }}</span>
        <Icon name="expand_more" :size="16" />
      </button>
    </template>
    <p v-if="providers.loading" role="status" class="px-3 py-1.5 text-[12px] text-surface-muted">Checking…</p>
    <MenuSection v-for="(info, i) in installed" :key="info.provider" :title="PROVIDERS[info.provider].tool"
      :divider="i > 0">
      <p v-if="unavailable(info)" class="px-3 py-1 text-[12px] text-surface-muted">{{ unavailable(info) }}</p>
      <MenuItem v-for="model in info.models" :key="model.id" :title="model.problem ?? undefined"
        :disabled="!!unavailable(info) || !!model.problem"
        :checked="choice.provider === info.provider && choice.model === model.id"
        @select="choose(withModel(choice, info.provider, model))">
        {{ model.name }}<span v-if="model.problem" class="text-surface-muted"> · limit reached</span>
      </MenuItem>
    </MenuSection>
    <MenuSection v-if="efforts.length" title="Effort" divider>
      <MenuItem :checked="!choice.effort" @select="choose({ ...choice, effort: null })">Model default</MenuItem>
      <MenuItem v-for="level in efforts" :key="level" :checked="choice.effort === level" @select="choose({ ...choice, effort: level })">
        {{ EFFORTS[level] }}
      </MenuItem>
    </MenuSection>
  </Dropdown>
</template>

<style scoped>
.picker {
  display:inline-flex; max-width:100%; align-items:center; gap:2px; border-radius:999px; padding:2px 8px;
  border:1px solid var(--surface-border); font-size:11.5px; background:var(--surface); color:var(--surface-fg);
}
.picker:hover:not(:disabled) { background:var(--surface-hover); }
.picker:disabled { opacity:.5; }
</style>
