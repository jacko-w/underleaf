<script setup lang="ts">
// Verify paper in three steps: choose sections, send them to the chosen tool, read the report.
// Underleaf reads the linked values and compares them itself. Nothing is sent without a click.
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { ai, type Prepared } from "../lib/ai";
import { research, type Attached, type Attachment, type Folder } from "../lib/chat";
import { openSettings } from "../lib/desk";
import { useDraft } from "../lib/drafts";
import { errorMessage } from "../lib/ipc";
import { choiceProblem, PROVIDERS, providers, type Choice } from "../lib/providers";
import { settings } from "../lib/settings";
import { compile, diagnostics, session, state } from "../lib/store";
import { prepareVerify, results, saveFirst, sendVerify, sentText, verify } from "../lib/verify";
import AttachmentPicker from "./AttachmentPicker.vue";
import Btn from "./Btn.vue";
import Icon from "./Icon.vue";
import LinkedResults from "./LinkedResults.vue";
import Panel from "./Panel.vue";
import ProviderPicker from "./ProviderPicker.vue";
import SectionPicker from "./SectionPicker.vue";
import VerifyReport from "./VerifyReport.vue";

type Step = "choose" | "send" | "text" | "report" | "links";
const wanted = useDraft<Step>("verify:step", () => verify.paper ? "report" : "choose");
/** The linked result being changed: "" is a new one. */
const editing = useDraft<string | null>("verify:editing", () => null);
const linksFrom = useDraft<Step>("verify:from", () => "choose");
const attached = useDraft<Attached[]>("verify:attached", () => []);

const choice = computed(() => settings.aiChoice.verify);
const provider = computed(() => PROVIDERS[choice.value.provider]);
const problem = computed(() => providers.list ? choiceProblem(providers.list, choice.value, "verify") : "");
const signedOut = computed(() => {
  const info = providers.list?.find(p => p.provider === choice.value.provider);
  return !!info?.installed && !info.signedIn;
});
const choose = (next: Choice) => { settings.aiChoice.verify = next; };

const tree = ref<InstanceType<typeof SectionPicker>>();
const report = ref<InstanceType<typeof VerifyReport>>();
const sections = ref<string[]>([]);
const titles = ref<string[]>([]);
const folders = ref<Folder[]>([]);
const linked = ref<number>();
const values = computed(() => attached.value.map(a => a.value));

/** What the Send button would send. It is only good for what it was built from. */
const prepared = ref<Prepared>();
const building = ref(false);
const preparing = ref(false);
const running = ref(false);
const buildErrors = ref<string[]>([]);
const failed = ref("");
/** The sources as they were when that was built. */
let texts: Record<string, string> = {};
let asked: string[] = [];
let revision = 0;

const step = computed<Step>(() => {
  const name = wanted.value;
  if (name === "report" && !verify.paper) return "choose";
  // What was built is gone with the panel, so its step starts over.
  if ((name === "send" || name === "text") && !prepared.value && !preparing.value && !failed.value) return "choose";
  return name;
});
/** The step that is showing, which its way back is named for. */
const back = computed(() => {
  switch (step.value) {
    case "send": return "Check";
    case "report": return "Report";
    case "text": return "Text to send";
    case "links": return editing.value === null ? "Linked results" : editing.value ? "Edit link" : "New link";
    default: return undefined;
  }
});
function goBack() {
  if (step.value === "links" && editing.value !== null) editing.value = null;
  else if (step.value === "links") wanted.value = linksFrom.value;
  else if (step.value === "text") wanted.value = "send";
  else {
    failed.value = "";
    wanted.value = "choose";
  }
}
function openLinks() {
  linksFrom.value = step.value;
  editing.value = null;
  wanted.value = "links";
}

const sent = computed(() => prepared.value && sentText(prepared.value.input));

function chooseSections(_: number, ids: string[]) {
  if (ids.join() === sections.value.join()) return;
  sections.value = ids;
  buildErrors.value = [];
}
function attach(label: string, value: Attachment) {
  attached.value.push({ label, value });
}

async function prepare() {
  const built = ++revision;
  prepared.value = undefined;
  preparing.value = true;
  failed.value = "";
  try {
    await saveFirst();
    const snapshot = Object.fromEntries(Object.entries(state.texts).filter(([path]) => path.endsWith(".tex")));
    const chosen = [...sections.value];
    const next = await prepareVerify(chosen, values.value, choice.value);
    if (built !== revision) return;
    prepared.value = next;
    texts = snapshot;
    asked = chosen;
  } catch (error) {
    if (built === revision) failed.value = errorMessage(error);
  } finally {
    if (built === revision) preparing.value = false;
  }
}

function proceed() {
  buildErrors.value = [];
  wanted.value = "send";
  return prepare();
}

/** Compiles as Compile does, then builds what would be sent if there were no errors. */
async function check() {
  building.value = true;
  buildErrors.value = [];
  failed.value = "";
  titles.value = tree.value?.chosen ?? [];
  try {
    await saveFirst();
    const waiting = async () => {
      while (state.compiling) await new Promise(resolve => setTimeout(resolve, 100));
    };
    await waiting();
    await compile(true);
    await waiting();
    if (state.compileError || !state.result?.success) {
      const found = diagnostics().errors.map(e => (e.line ? `${e.file ?? ""}:${e.line} ` : "") + e.message);
      buildErrors.value = state.compileError ? [state.compileError] : found.length ? found : ["The build failed."];
    } else {
      await proceed();
    }
  } catch (error) {
    failed.value = errorMessage(error);
  } finally {
    building.value = false;
  }
}

async function send() {
  const request = prepared.value;
  if (!request || running.value) return;
  const generation = session.generation;
  running.value = true;
  failed.value = "";
  verify.paper = null;
  try {
    const { report, ...usage } = await sendVerify(request.id, choice.value);
    if (generation !== session.generation) return;
    verify.paper = { provider: request.choice.provider, report, usage, sections: asked, texts, applied: [], changed: false };
    wanted.value = "report";
  } catch (error) {
    failed.value = errorMessage(error);
    // Each preview is sent once: the next click needs a new one.
    running.value = false;
    const why = failed.value;
    await prepare();
    failed.value = why;
  } finally {
    running.value = false;
  }
}

// Another scope or recipient: what was built no longer applies, and nothing is sent by itself.
watch(() => JSON.stringify([choice.value, sections.value, values.value]), () => {
  if (running.value) return;
  revision++;
  prepared.value = undefined;
  if (wanted.value === "send" || wanted.value === "text") void prepare();
});

onBeforeUnmount(() => {
  if (running.value) void ai.cancel();
});

onMounted(async () => {
  try {
    folders.value = await research.folders();
    linked.value = (await results.links()).length;
  } catch (error) {
    failed.value = errorMessage(error);
  }
});
watch(step, async name => {
  if (name === "choose") linked.value = (await results.links().catch(() => [])).length;
});
</script>

<template>
  <Panel title="Verify paper" width="42rem" :reading="step === 'report'" :back="back" @back="goBack">
    <template v-if="step === 'choose' || step === 'send'" #controls>
      <span class="ml-1 flex-1 text-right text-[13px] whitespace-nowrap text-surface-muted">Share with</span>
      <ProviderPicker :choice="choice" place="verify" :disabled="building || running" @choose="choose" />
    </template>

    <div class="text-[13px]">
      <template v-if="step === 'choose' || step === 'send'">
        <button v-if="signedOut" class="link mb-3" @click="openSettings('ai')">
          Sign in to {{ provider.name }}<Icon name="chevron_right" :size="15" />
        </button>
        <p v-else-if="problem" role="alert" class="mb-3 text-danger">{{ problem }} <button class="link" @click="openSettings('ai')">Open Settings</button></p>
        <p v-if="providers.error" role="alert" class="mb-3 text-danger">{{ providers.error }}</p>
      </template>

      <template v-if="step === 'choose'">
        <div class="flex items-center">
          <h3 class="group-label flex-1">Sections to check</h3>
          <button class="all" @click="tree?.toggleAll()">{{ tree?.all ? "Clear" : "Select all" }}</button>
        </div>
        <!-- What is being built can't change meanwhile. -->
        <fieldset :disabled="building" class="min-w-0 px-1">
          <SectionPicker ref="tree" use="ai" tree @change="chooseSections" />
        </fieldset>

        <h3 class="group-label mt-5">Also share</h3>
        <ul v-if="attached.length" aria-label="Attachments" class="mb-1 flex flex-col gap-1 px-1">
          <li v-for="(item, i) in attached" :key="i" class="flex items-center gap-2">
            <span class="min-w-0 flex-1 truncate" :title="item.label">{{ item.label }}</span>
            <button :aria-label="`Remove ${item.label}`" @click="attached.splice(i, 1)"><Icon name="close" :size="14" /></button>
          </li>
        </ul>
        <AttachmentPicker list class="px-1" :folders="folders" @attach="attach" />

        <button class="tile mt-5 flex items-center gap-2" @click="openLinks">
          <b class="flex-1">Linked results</b>
          <span v-if="linked !== undefined" class="tabular-nums text-surface-muted">{{ linked }}</span>
          <Icon name="chevron_right" :size="17" />
        </button>

        <div v-if="buildErrors.length" role="alert" class="mt-3">
          <p class="font-semibold text-danger">The build failed.</p>
          <ul class="mt-1 max-h-28 overflow-auto font-mono text-[11.5px]">
            <li v-for="(error, i) in buildErrors.slice(0, 20)" :key="i">{{ error }}</li>
          </ul>
          <button class="link mt-1" :disabled="!!problem" @click="proceed">Continue without a build</button>
        </div>
        <p v-if="building" role="status" class="mt-3 text-surface-muted">Building…</p>
        <p v-if="failed" role="alert" class="mt-3 text-danger">{{ failed }}</p>

        <div class="panel-actions">
          <Btn v-if="verify.paper" @click="wanted = 'report'">Last report</Btn>
          <Btn variant="primary" :disabled="!providers.list || !!problem || !sections.length || building" @click="check">Continue</Btn>
        </div>
      </template>

      <template v-else-if="step === 'send'">
        <p v-if="preparing" role="status" class="text-surface-muted">Preparing…</p>
        <ul v-if="sent" aria-label="What will be shared" class="flex flex-col gap-2.5">
          <li v-for="(title, i) in titles" :key="i" class="tile mb-0!">{{ title }}</li>
          <li v-if="sent.linked.length" class="tile mb-0!">
            {{ sent.linked.length }} linked {{ sent.linked.length === 1 ? "result" : "results" }}
            <span class="block text-surface-muted">What each measures, never its value</span>
          </li>
          <li v-for="(item, i) in attached" :key="`a${i}`" class="tile mb-0!">{{ item.label }}</li>
        </ul>
        <p v-if="prepared?.withheld" class="mt-2 text-surface-muted">Some chosen sections changed or are only partly included.</p>
        <p v-if="sent" class="mt-3 text-[12px] text-surface-muted">{{ provider.adds }}</p>
        <p v-if="running" role="status" class="mt-3 font-semibold">Checking with {{ provider.name }}…</p>
        <p v-if="failed" role="alert" class="mt-3 text-danger">{{ failed }}</p>
        <div class="panel-actions">
          <Btn v-if="sent" @click="wanted = 'text'">View text</Btn>
          <Btn v-if="running" @click="ai.cancel()">Stop</Btn>
          <Btn v-else variant="primary" :disabled="!prepared || !!problem" @click="send">Send to {{ provider.name }}</Btn>
        </div>
      </template>

      <div v-else-if="step === 'text' && sent" role="document" aria-label="Text to send" class="select-text">
        <section v-for="(part, i) in sent.sections" :key="i" class="mb-4">
          <h3 v-if="part.title" class="mb-1 text-[15px] font-semibold">{{ part.title }}</h3>
          <p class="whitespace-pre-wrap [overflow-wrap:anywhere]">{{ part.text }}</p>
        </section>
        <template v-for="group in [{ name: 'Linked results', items: sent.linked }, { name: 'Attached', items: sent.attached }]" :key="group.name">
          <template v-if="group.items.length">
            <h3 class="group-label">{{ group.name }}</h3>
            <p v-for="(item, i) in group.items" :key="i" class="tile whitespace-pre-wrap">{{ item }}</p>
          </template>
        </template>
      </div>

      <VerifyReport v-else-if="step === 'report' && verify.paper" ref="report" :run="verify.paper" @links="openLinks" />

      <LinkedResults v-else-if="step === 'links'" v-model="editing" />
    </div>

    <!-- What is ticked can be applied from anywhere in a long report. -->
    <template v-if="step === 'report' && report && (report.count || report.failed)" #pinned>
      <div class="flex items-center justify-end gap-2">
        <p v-if="report.failed" role="alert" class="mr-auto text-[13px] text-danger">{{ report.failed }}</p>
        <Btn v-if="report.count" variant="primary" class="shrink-0" :disabled="report.applying" @click="report.apply()">
          Apply {{ report.count }} {{ report.count === 1 ? "correction" : "corrections" }}
        </Btn>
      </div>
    </template>
  </Panel>
</template>

<style scoped>
.link { display:inline-flex; align-items:center; font-weight:600; color:var(--action-ink, var(--ol-green)); }
.link:hover:enabled { text-decoration:underline; }
.all { flex:none; margin:-4px 0 4px; border-radius:8px; padding:3px 6px; font-size:12.5px; color:var(--muted-ink, var(--surface-muted)); }
.all:hover { color:var(--ink, var(--surface-fg)); }
</style>
