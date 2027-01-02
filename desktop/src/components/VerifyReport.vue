<script setup lang="ts">
// What Underleaf made of the reply, one item each, what doesn't match first. There is no overall pass.
import { computed, ref, watch } from "vue";
import { errorMessage } from "../lib/ipc";
import { useHost } from "../lib/host";
import { PROVIDERS } from "../lib/providers";
import { gotoLocation } from "../lib/store";
import { applyUpdates, textChanged, type Claim, type Finding, type Run } from "../lib/verify";
import Btn from "./Btn.vue";
import Icon from "./Icon.vue";

const props = defineProps<{ run: Run }>();
const emit = defineEmits<{ links: [] }>();
const host = useHost();

const ticked = ref<number[]>([]);
const applying = ref(false);
const failed = ref("");
watch(() => props.run, () => { ticked.value = []; failed.value = ""; });

const report = computed(() => props.run.report);
const provider = computed(() => PROVIDERS[props.run.provider].name);
const can = (claim: Claim) => claim.status === "outdated" && claim.replacement !== null && !props.run.applied.includes(claim.id);
const offered = computed(() => report.value.claims.filter(can).map(c => c.id));

const words = {
  outdated: ["Doesn’t match", "error"],
  conflicting: ["Claims disagree", "warning"],
  unverifiable: ["Can’t check", "help"],
  verified: ["Matches", "check_circle"],
} as const;

type Item = { claim?: Claim; finding?: Finding };
const rank = ({ claim, finding }: Item) => claim
  ? { outdated: 0, conflicting: 1, unverifiable: 3, verified: 4 }[claim.status]
  : { inconsistent: 2, unverifiable: 3, consistent: 5 }[finding!.status];
/** The sort keeps document order within each rank. */
const items = computed<Item[]>(() => [
  ...report.value.claims.map(claim => ({ claim })), ...report.value.findings.map(finding => ({ finding })),
].sort((a, b) => rank(a) - rank(b)));
const count = (...statuses: Claim["status"][]) => report.value.claims.filter(c => statuses.includes(c.status)).length;
const tally = computed(() => {
  const no = count("outdated", "conflicting");
  const yes = count("verified");
  const unknown = count("unverifiable");
  return [no && `${no} ${no === 1 ? "doesn’t" : "don’t"} match`, yes && `${yes} ${yes === 1 ? "matches" : "match"}`,
    unknown && `${unknown} can’t be checked`].filter(Boolean).join(" · ");
});

/** Where the linked value came from. */
const source = ({ link }: Claim) => link && [
  `${link.file}, ${link.selection}${link.calculation ? ` (${link.calculation})` : ""}`, link.figure,
].filter(Boolean).join(" · ");

function jump(path: string, line: number) {
  // The Classic dialog would stay over the line. The report is still there when it opens again.
  if (host.kind === "dialog") host.close();
  void gotoLocation(path, line);
}

async function apply() {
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
  <section aria-label="Report" class="[overflow-wrap:anywhere]">
    <header class="mx-1 mb-3">
      <h3 v-if="tally" class="text-[15px] font-semibold">{{ tally }}</h3>
      <p role="status" class="text-surface-muted">
        {{ report.checked }} of {{ report.total }} sections checked.
        <template v-if="report.total > report.checked">{{ report.total - report.checked }} withheld and not assessed.</template>
      </p>
      <p v-if="run.changed" role="status" class="text-danger">Corrections applied. Check again to confirm them.</p>
      <p v-else-if="textChanged(run)" role="status" class="text-danger">Text changed since this check</p>
      <p v-if="report.discarded" class="text-surface-muted">
        {{ report.discarded }} reply {{ report.discarded === 1 ? "item was" : "items were" }} discarded as unsupported.
      </p>
      <p v-if="!items.length" class="text-surface-muted">{{ provider }} reported no numbers or findings. That is not a pass.</p>
    </header>

    <article v-for="({ claim, finding }, i) in items" :key="claim?.id ?? `f${i}`" class="tile" :data-status="(claim ?? finding)!.status">
      <div class="flex items-center gap-1.5">
        <template v-if="claim">
          <Icon :name="words[claim.status][1]" :size="17" :class="claim.status === 'verified' ? 'text-accent' : 'text-danger'" />
          <strong>{{ words[claim.status][0] }}</strong>
          <span v-if="run.applied.includes(claim.id)" class="text-surface-muted">· Applied</span>
        </template>
        <strong v-else class="capitalize">{{ finding!.category }}</strong>
        <span class="flex-1" />
        <button v-if="(claim ?? finding)!.path && (claim ?? finding)!.line" class="place" title="Go to this line"
          @click="jump((claim ?? finding)!.path!, (claim ?? finding)!.line!)">
          {{ (claim ?? finding)!.path }}:{{ (claim ?? finding)!.line }}<Icon name="chevron_right" :size="15" />
        </button>
      </div>

      <template v-if="claim">
        <dl class="values">
          <div><dt>In the paper</dt><dd>{{ claim.number }}</dd></div>
          <div><dt>Linked result</dt><dd>{{ claim.current ?? "—" }}</dd></div>
        </dl>
        <p class="whitespace-pre-wrap">{{ claim.before }}<mark>{{ claim.number }}</mark>{{ claim.after }}</p>
        <p v-if="claim.reason" class="mt-1.5">{{ claim.reason }}</p>
        <p class="meta">{{ [claim.section, claim.link?.name].filter(Boolean).join(" · ") }}</p>
        <p v-if="claim.link" class="meta mt-0!">{{ source(claim) }}</p>
        <p v-if="claim.link?.stale" class="mt-1 text-[12px] text-danger">Results changed since the figure was linked.</p>
        <label v-if="can(claim)" class="mt-2 flex items-center gap-2 font-semibold">
          <input v-model="ticked" type="checkbox" :value="claim.id" :aria-label="`Update ${claim.number} to ${claim.replacement}`" />
          Change to {{ claim.replacement }}
        </label>
      </template>
      <template v-else-if="finding">
        <p class="mt-1.5 italic">“{{ finding.quote }}”</p>
        <p class="mt-1">{{ finding.explanation }}</p>
        <p class="meta">
          {{ [finding.section, `${provider}’s assessment: ${finding.status}`, finding.evidence.join("; ")].filter(Boolean).join(" · ") }}
        </p>
      </template>
    </article>

    <p v-if="failed" role="alert" class="text-danger">{{ failed }}</p>
    <div class="panel-actions">
      <Btn class="mr-auto -ml-3" @click="emit('links')">Linked results</Btn>
      <template v-if="offered.length">
        <Btn @click="ticked = [...offered]">Select all outdated</Btn>
        <Btn variant="primary" :disabled="applying || !ticked.length" @click="apply">
          Apply {{ ticked.length || "" }} {{ ticked.length === 1 ? "correction" : "corrections" }}
        </Btn>
      </template>
    </div>
  </section>
</template>

<style scoped>
.place { display:inline-flex; min-width:0; align-items:center; font-size:12.5px; font-weight:500; color:var(--action-ink); text-align:right; }
.place:hover { text-decoration:underline; }
.values { display:flex; flex-wrap:wrap; gap:6px 28px; margin:8px 0; }
.values dt { font-size:11.5px; color:var(--muted-ink, var(--surface-muted)); }
.values dd { font-size:19px; font-weight:600; font-variant-numeric:tabular-nums; }
mark { color:inherit; padding:0 2px; border-radius:3px; background:var(--mark); }
.meta { margin-top:6px; font-size:12px; color:var(--muted-ink, var(--surface-muted)); }
</style>
