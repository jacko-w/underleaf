<script setup lang="ts">
// What Underleaf made of the reply, in document order. There is no overall pass.
import { computed, ref, watch } from "vue";
import { errorMessage } from "../lib/ipc";
import { PROVIDERS } from "../lib/providers";
import { gotoLocation, state } from "../lib/store";
import { applyUpdates, textChanged, type Claim, type Run } from "../lib/verify";
import Btn from "./Btn.vue";
import Icon from "./Icon.vue";

const props = defineProps<{ run: Run; apply: boolean }>();

const ticked = ref<number[]>([]);
const applying = ref(false);
const failed = ref("");
watch(() => props.run, () => { ticked.value = []; failed.value = ""; });

const report = computed(() => props.run.report);
const provider = computed(() => PROVIDERS[props.run.provider].name);
const can = (claim: Claim) => props.apply && claim.status === "outdated" && claim.replacement !== null
  && !props.run.applied.includes(claim.id);
const offered = computed(() => report.value.claims.filter(can).map(c => c.id));
const groups = computed(() => [...report.value.outline, null]
  .map(title => ({
    title,
    claims: report.value.claims.filter(c => c.section === title),
    findings: report.value.findings.filter(f => f.section === title),
  }))
  .filter(g => g.claims.length || g.findings.length));

const words = {
  verified: ["Verified", "check_circle"],
  outdated: ["Outdated", "update"],
  conflicting: ["Conflicting", "warning"],
  unverifiable: ["Unverifiable", "help"],
} as const;

/** The reported value, the current one, and where it came from. */
function detail({ number, current, link }: Claim) {
  return [
    `Reported ${number}${current === null ? "" : `, now ${current}`}`,
    link && `${link.name}: ${link.file}, ${link.selection}${link.calculation ? ` (${link.calculation})` : ""}`,
    link?.figure,
    link?.stale && "results changed since the figure was linked",
  ].filter(Boolean).join(" · ");
}

function jump(path: string | null, line: number | null) {
  if (!path || !line) return;
  if (state.ui.layout === "pdf") state.ui.layout = "split";
  void gotoLocation(path, line);
}

async function applyTicked() {
  if (applying.value) return;
  applying.value = true;
  failed.value = "";
  try {
    await applyUpdates(props.run, ticked.value.filter(id => offered.value.includes(id)));
    ticked.value = [];
  } catch (error) {
    failed.value = errorMessage(error);
  } finally {
    applying.value = false;
  }
}
</script>

<template>
  <section aria-label="Report" class="flex flex-col gap-3 [overflow-wrap:anywhere]">
    <p role="status" class="font-semibold">
      {{ report.checked }} of {{ report.total }} sections checked.
      <template v-if="report.total > report.checked">{{ report.total - report.checked }} withheld and not assessed.</template>
    </p>
    <p v-if="run.changed" role="status" class="text-danger">Results changed: run again</p>
    <p v-else-if="textChanged(run)" role="status" class="text-danger">Text changed since this check</p>
    <p v-if="report.discarded" class="text-surface-muted">
      {{ report.discarded }} reply {{ report.discarded === 1 ? "item was" : "items were" }} discarded as unsupported.
    </p>
    <p v-if="!groups.length" class="text-surface-muted">{{ provider }} reported no numbers or findings. That is not a pass.</p>

    <div v-for="group in groups" :key="group.title ?? ''" class="flex flex-col gap-2">
      <h3 class="font-semibold">{{ group.title ?? "Not placed" }}</h3>

      <article v-for="claim in group.claims" :key="claim.id" class="rounded-xl bg-sidebar-hover p-2.5">
        <div class="flex items-center gap-1.5">
          <Icon :name="words[claim.status][1]" :size="16" :class="{ 'text-danger': claim.status !== 'verified' }" />
          <strong>{{ words[claim.status][0] }}</strong>
          <span v-if="run.applied.includes(claim.id)">· Applied</span>
          <span class="flex-1" />
          <button v-if="claim.path" class="font-mono text-[11px] text-surface-muted underline"
            @click="jump(claim.path, claim.line)">{{ claim.path }}:{{ claim.line }}</button>
        </div>
        <label v-if="can(claim)" class="mt-1 flex items-start gap-2">
          <input v-model="ticked" type="checkbox" :value="claim.id" class="mt-1"
            :aria-label="`Update ${claim.number} to ${claim.replacement}`" />
          <span class="whitespace-pre-wrap">{{ claim.before }}<del class="text-danger">{{ claim.number }}</del><ins class="font-semibold">{{ claim.replacement }}</ins>{{ claim.after }}</span>
        </label>
        <p v-else class="mt-1 whitespace-pre-wrap">{{ claim.before }}<strong v-if="claim.path">{{ claim.number }}</strong>{{ claim.after }}</p>
        <p v-if="claim.reason" class="mt-1">{{ claim.reason }}</p>
        <p class="mt-1 text-[12px] text-surface-muted">{{ detail(claim) }}</p>
      </article>

      <article v-for="(finding, i) in group.findings" :key="i" class="rounded-xl border border-surface-border p-2.5">
        <div class="flex items-center gap-1.5">
          <strong class="capitalize">{{ finding.category }}</strong>
          <span>· {{ provider }}'s assessment: {{ finding.status }}</span>
          <span class="flex-1" />
          <button v-if="finding.path" class="font-mono text-[11px] text-surface-muted underline"
            @click="jump(finding.path, finding.line)">{{ finding.path }}:{{ finding.line }}</button>
        </div>
        <p class="mt-1 italic">“{{ finding.quote }}”</p>
        <p class="mt-1">{{ finding.explanation }}</p>
        <p v-if="finding.evidence.length" class="mt-1 text-[12px] text-surface-muted">{{ finding.evidence.join("; ") }}</p>
      </article>
    </div>

    <p v-if="failed" role="alert" class="text-danger">{{ failed }}</p>
    <div v-if="offered.length" class="flex flex-wrap gap-2">
      <Btn @click="ticked = [...offered]">Select all outdated</Btn>
      <Btn variant="primary" :disabled="applying || !ticked.length" @click="applyTicked">
        Apply numerical updates ({{ ticked.length }})
      </Btn>
    </div>
    <p class="text-[11px] text-surface-muted">
      {{ run.usage.inputTokens.toLocaleString() }} input and {{ run.usage.outputTokens.toLocaleString() }} output tokens
    </p>
  </section>
</template>
