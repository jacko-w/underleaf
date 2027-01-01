<script setup lang="ts">
// Which tool, model and effort an AI request goes to, beside each AI input. Only the author
// changes it.
import { computed, onMounted } from "vue";
import {
  choiceLabel, EFFORTS, loadProviders, PROVIDERS, providers, sameChoice, withModel,
  type Choice, type Place,
} from "../lib/providers";
import Dropdown from "./Dropdown.vue";
import Icon from "./Icon.vue";
import MenuItem from "./MenuItem.vue";
import MenuSection from "./MenuSection.vue";

const props = defineProps<{
  choice: Choice;
  place: Place;
  disabled?: boolean;
  /** Ask's row under its message field: a short name, and a list that opens above the field. */
  above?: () => Element | null | undefined;
}>();
const emit = defineEmits<{ choose: [choice: Choice] }>();

const installed = computed(() =>
  providers.list?.filter(p => p.installed && (props.place !== "research" || p.chat)) ?? []);
const label = computed(() => choiceLabel(providers.list, props.choice));
/** Such as `Codex Luna`, without the family both share. */
const short = computed(() => {
  const { provider, model } = props.choice;
  const name = installed.value.find(p => p.provider === provider)?.models.find(m => m.id === model)?.name ?? model;
  return `${PROVIDERS[provider].name} ${name.replace(/^(claude|gpt-?[\d.]+)[-\s]*/i, "") || name}`;
});
const efforts = computed(() => installed.value
  .find(p => p.provider === props.choice.provider)?.models
  .find(m => m.id === props.choice.model)?.efforts ?? []);

/** Picking what is already chosen changes nothing, so a preview stays. */
function choose(next: Choice) {
  if (!sameChoice(next, props.choice)) emit("choose", next);
}

onMounted(() => void loadProviders());
</script>

<template>
  <Dropdown label="AI provider" :width="above ? 224 : 260" :anchor="above">
    <template #trigger="{ toggle, open }">
      <button type="button" :class="above ? 'quiet-picker' : 'picker'" :disabled="disabled" aria-haspopup="menu"
        :aria-expanded="open" :title="above ? `${label} · Change model` : 'Provider, model and effort'"
        :aria-label="above ? `${label} · Change model` : undefined" @click="toggle">
        <span class="truncate">{{ above ? short : label }}</span>
        <Icon name="expand_more" :size="above ? 14 : 16" />
      </button>
    </template>
    <p v-if="providers.loading" role="status" class="px-3 py-1.5 text-[12px] text-surface-muted">Checking…</p>
    <MenuSection v-for="(info, i) in installed" :key="info.provider" :title="PROVIDERS[info.provider].tool"
      :divider="i > 0">
      <p v-if="info.problem" class="px-3 py-1 text-[12px] text-surface-muted">{{ info.problem }}</p>
      <MenuItem v-for="model in info.models" :key="model.id" :title="model.problem ?? undefined"
        :disabled="!!info.problem || !!model.problem"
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
.quiet-picker {
  display:inline-flex; max-width:100%; min-width:0; align-items:center; gap:2px; border-radius:8px; padding:4px 2px;
  font-size:12px; color:var(--muted-ink, var(--surface-muted)); white-space:nowrap;
}
.quiet-picker:hover:not(:disabled) { color:var(--ink, var(--surface-fg)); }
.quiet-picker:disabled { opacity:.6; }
</style>
