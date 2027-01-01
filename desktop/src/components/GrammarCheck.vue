<script setup lang="ts">
// Starts a grammar check: who it is shared with, and which sections. What it finds is in the text.
import { computed, h, onMounted, ref, watch } from "vue";
import type { Prepared } from "../lib/ai";
import { openSettings } from "../lib/desk";
import { visibility, type SectionRow } from "../lib/exporting";
import { check, grammar, prepareCheck, prose, stopCheck } from "../lib/grammarActions";
import { useHost } from "../lib/host";
import { errorMessage } from "../lib/ipc";
import { openPopover } from "../lib/overlay";
import { choiceProblem, loadProviders, PROVIDERS, providers, type Choice } from "../lib/providers";
import { settings } from "../lib/settings";
import { flushSave } from "../lib/store";
import Btn from "./Btn.vue";
import Icon from "./Icon.vue";
import Panel from "./Panel.vue";
import ProviderPicker from "./ProviderPicker.vue";
import SectionPicker from "./SectionPicker.vue";

const host = useHost();
const choice = computed(() => settings.aiChoice.grammar);
const provider = computed(() => PROVIDERS[choice.value.provider]);
const problem = computed(() => providers.list ? choiceProblem(providers.list, choice.value, "grammar") : "");
const signedOut = computed(() => {
  const info = providers.list?.find(p => p.provider === choice.value.provider);
  return !!info?.installed && !info.signedIn;
});

const rows = ref<SectionRow[]>();
const chosen = ref<string[]>([]);
const names = computed(() => rows.value?.filter(r => chosen.value.includes(r.id)).map(r => r.title).join(" · "));
/** Shows the whole list. Later checks start from the names of the sections last chosen. */
const choosing = ref(false);

/** What a click sends. It is built again on the click, and has to be the same. */
const shown = ref<Prepared>();
const failed = ref("");
const drifted = ref(false);
const starting = ref(false);
const ready = computed(() => !!providers.list && !problem.value && !!shown.value && !starting.value && !grammar.running);

let latest = 0;
async function refresh() {
  const mine = ++latest;
  shown.value = undefined;
  failed.value = "";
  drifted.value = false;
  if (!chosen.value.length) return;
  try {
    const next = await prepareCheck(chosen.value, choice.value);
    if (mine === latest) shown.value = next;
  } catch (error) {
    if (mine === latest) failed.value = errorMessage(error);
  }
}

async function load() {
  try {
    await flushSave();
    const { sections } = await visibility.outline("grammar");
    rows.value = sections;
    chosen.value = sections.filter(r => r.state === "visible").map(r => r.id);
    choosing.value = !chosen.value.length || sections.some(r => r.state === "changed");
    await refresh();
  } catch (error) {
    failed.value = errorMessage(error);
  }
}

/** Another scope or recipient: the last failure no longer applies. */
function again() {
  if (!grammar.running) grammar.error = "";
  void refresh();
}

function choose(ids: string[]) {
  if (ids.join() === chosen.value.join()) return;
  chosen.value = ids;
  again();
}

async function start() {
  if (!ready.value) return;
  starting.value = true;
  const mine = ++latest;
  try {
    const now = await check(shown.value!, chosen.value, choice.value);
    if (!now) return host.close();
    if (mine !== latest) return;
    shown.value = now;
    drifted.value = true;
  } catch (error) {
    if (mine === latest) failed.value = errorMessage(error);
  } finally {
    starting.value = false;
  }
}

/** Takes the popover's place, with the way back. */
function viewText(event: MouseEvent) {
  const paragraphs = prose(shown.value!);
  const { name, adds } = provider.value;
  openPopover({
    id: "grammar-text", anchor: event.currentTarget as Element, label: `Text for ${name}`, width: 312,
    body: () => h("div", { class: "mt-2 flex flex-col gap-2.5 select-text" }, [
      ...paragraphs.map(text => h("p", text)),
      h("p", { class: "text-[12px] text-surface-muted" }, `▢ stands for maths, citations and other source, which stay here. ${adds}`),
    ]),
  });
}

watch(choice, again);
onMounted(() => {
  void loadProviders();
  void load();
});
</script>

<template>
  <Panel title="Grammar check" width="26rem">
    <template #controls>
      <span class="flex-1 font-semibold whitespace-nowrap">Share with</span>
      <ProviderPicker :choice="choice" place="grammar" :disabled="grammar.running || starting"
        @choose="(next: Choice) => { settings.aiChoice.grammar = next; }" />
    </template>

    <div class="flex flex-col gap-3 text-[13px]" :class="{ '-mb-2': choosing }">
      <button v-if="signedOut" class="link" @click="openSettings('ai')">
        Sign in to {{ provider.name }}<Icon name="chevron_right" :size="15" />
      </button>
      <p v-else-if="problem" role="alert" class="text-danger">{{ problem }} <button class="link" @click="openSettings('ai')">Open Settings</button></p>
      <p v-if="providers.error" role="alert" class="text-danger">{{ providers.error }} <button class="link" @click="loadProviders(true)">Try again</button></p>

      <!-- What is being checked can't change meanwhile. -->
      <fieldset :disabled="grammar.running || starting" class="min-w-0">
        <SectionPicker v-if="choosing" use="grammar" class="sections max-h-[min(44vh,21rem)]" @change="(_, ids) => choose(ids)" />
        <button v-else-if="names" class="scope" title="Change sections" @click="choosing = true">
          <span class="line-clamp-3 flex-1">{{ names }}</span><Icon name="chevron_right" :size="16" />
        </button>
        <p v-else-if="!failed" class="text-surface-muted">Reading the document…</p>
      </fieldset>

      <p v-if="shown?.withheld" class="text-surface-muted">Some chosen sections changed or are only partly included.</p>
      <p v-if="drifted" role="alert">Your text changed, so nothing was sent. Check again to send it as it is now.</p>
      <p v-if="failed || grammar.error" role="alert" class="text-danger">{{ failed || grammar.error }}</p>
    </div>

    <template #actions>
      <Btn v-if="shown" class="-ml-3" @click="viewText">View text</Btn>
      <span class="flex-1" />
      <Btn v-if="grammar.running" :disabled="grammar.stopping" @click="stopCheck">Stop</Btn>
      <Btn v-else variant="primary" :disabled="!ready" @click="start">Check grammar</Btn>
    </template>
  </Panel>
</template>

<style scoped>
.sections :deep(.btn) { margin:-6px 0 -2px -12px; }
.sections :deep(li:first-child > p) { margin-top:0; }
/* A long list fades at its end instead of looking finished. */
.sections :deep(ul) { padding-bottom:16px; mask-image:linear-gradient(black calc(100% - 22px), transparent); -webkit-mask-image:linear-gradient(black calc(100% - 22px), transparent); }
.link { display:inline-flex; align-items:center; align-self:flex-start; font-weight:600; color:var(--action-ink, var(--ol-green)); }
.link:hover { text-decoration:underline; }
.scope { display:flex; width:calc(100% + 16px); align-items:center; gap:6px; margin:-5px -8px; padding:5px 8px; border-radius:10px; text-align:left; }
.scope:hover:enabled { background:var(--surface-hover); }
</style>
