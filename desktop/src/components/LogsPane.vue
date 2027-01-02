<script setup lang="ts">
// What the last compile said, errors first. Each leads to its line. It takes the PDF's place.
import { computed, onMounted, ref, watch } from "vue";
import type { Diagnostic } from "../lib/ipc";
import { ENGINE_LABELS, ipc } from "../lib/ipc";
import { allFiles, compile, diagnostics, gotoLocation, recompileFromScratch, state } from "../lib/store";
import { useHost } from "../lib/host";
import { hintFor, type LogHint } from "../lib/latex";
import Btn from "./Btn.vue";
import Icon from "./Icon.vue";
import Panel from "./Panel.vue";

defineProps<{ /** Where the way back leads. */ back: string }>();
const emit = defineEmits<{ close: [] }>();

const compact = useHost().kind === "panel";
const d = computed(() => diagnostics());
const rawLog = ref("");
const groups = computed(() => {
  const main = state.mainDocument ? state.texts[state.mainDocument] ?? "" : "";
  const files = allFiles(state.tree);
  const engine = state.result?.engine ?? state.engine;
  return [
    { label: "Errors", items: d.value.errors, bad: true },
    { label: "Warnings", items: d.value.warnings, bad: false },
    { label: "Typesetting", items: d.value.badBoxes, bad: false },
  ].filter(g => g.items.length)
    .map(g => ({ ...g, items: g.items.map(item => ({ item, hint: hintFor(item.message, engine, main, files) })) }));
});
const summary = computed(() => {
  if (state.compiling) return "Compiling…";
  if (state.compileError) return "Compilation could not start.";
  const result = state.result;
  if (!result) return "No compile output yet.";
  if (!result.success) {
    return result.pdf_path ? "Compiled with errors, so the PDF may be incomplete."
      : `This project did not compile.${state.pdfData ? " The PDF is the last one that built." : ""}`;
  }
  return groups.value.length ? "" : "No errors or warnings.";
});

watch(
  () => [state.ui.showRawLog, state.result] as const,
  async ([show, result]) => {
    if (!show || !result) return;
    rawLog.value = result.log_path
      ? await ipc.readFile(result.log_path).catch(() => result.stdout)
      : `${result.stdout}\n${result.stderr}`;
  },
  { immediate: true },
);

function switchEngine(engine: LogHint["switchTo"]) {
  if (!engine) return;
  state.engine = engine;
  void compile();
}

function location(item: Diagnostic) {
  const file = item.file ?? state.mainDocument ?? "";
  return item.line ? `${file}, line ${item.line}` : file;
}

// The button that opened this is out of sight now. A compile that fails while someone types keeps them there.
const panel = ref<InstanceType<typeof Panel>>();
const asked = !!document.activeElement?.closest("[data-layer=pdf]");
onMounted(() => { if (asked) panel.value?.scroller?.focus({ preventScroll: true }); });
</script>

<template>
  <Panel ref="panel" title="Logs" :back="compact ? (state.ui.showRawLog ? 'Logs' : back) : undefined"
    @back="state.ui.showRawLog ? (state.ui.showRawLog = false) : emit('close')">
    <template v-if="!compact" #controls>
      <header class="flex h-10 shrink-0 items-center gap-2 border-b border-surface-border px-4">
        <h3 class="text-[14px] font-semibold">Logs</h3>
        <span v-if="state.result" class="text-[12px] text-surface-muted">
          {{ state.result.engine }} · {{ (state.result.duration_ms / 1000).toFixed(1) }}s
        </span>
        <div class="flex-1" />
        <button class="rounded p-1 text-surface-muted hover:bg-surface-hover" title="Close logs" @click="emit('close')">
          <Icon name="close" :size="18" />
        </button>
      </header>
    </template>

    <div class="text-[13px] select-text" :class="{ 'p-4': !compact }">
      <pre v-if="compact && state.ui.showRawLog" aria-label="Full log" class="raw">{{ rawLog }}</pre>
      <template v-else>
        <p v-if="summary" role="status" class="mx-1 mb-3 font-semibold">{{ summary }}</p>
        <article v-if="state.compileError" class="tile text-danger">{{ state.compileError }}</article>
        <template v-else-if="state.result">
          <section v-for="group in groups" :key="group.label" :aria-label="group.label">
            <h3 class="group-label" :class="{ 'text-danger': group.bad }">{{ group.label }} · {{ group.items.length }}</h3>
            <article v-for="({ item, hint }, i) in group.items" :key="i" class="tile">
              <button class="block w-full text-left" :title="item.line ? 'Go to this line' : 'Open file'"
                @click="gotoLocation(item.file, item.line)">
                <span class="block font-mono text-[12px] leading-relaxed break-words whitespace-pre-wrap">{{ item.message }}</span>
                <span class="where">{{ location(item) }}<Icon name="chevron_right" :size="15" /></span>
              </button>
              <div v-if="hint" class="mt-2.5">
                <p class="text-[12.5px] text-surface-muted">{{ hint.text }}</p>
                <button v-if="hint.switchTo" class="link mt-1" @click="switchEngine(hint.switchTo)">
                  Switch to {{ ENGINE_LABELS[hint.switchTo] }} and recompile
                </button>
              </div>
            </article>
          </section>
        </template>

        <div class="panel-actions">
          <template v-if="state.result">
            <Btn @click="state.ui.showRawLog = !state.ui.showRawLog">{{ !compact && state.ui.showRawLog ? "Hide full log" : "Full log" }}</Btn>
            <Btn title="Delete the build files and compile again" @click="recompileFromScratch()">Clean build</Btn>
          </template>
          <Btn variant="primary" :disabled="state.compiling" @click="compile()">Compile</Btn>
        </div>
        <pre v-if="!compact && state.ui.showRawLog" aria-label="Full log" class="raw mt-3">{{ rawLog }}</pre>
      </template>
    </div>
  </Panel>
</template>

<style scoped>
.group-label { margin-top:16px; }
.where { display:flex; align-items:center; margin-top:6px; color:var(--action-ink); font-size:12.5px; font-weight:500; overflow-wrap:anywhere; }
.link { color:var(--action-ink); font-weight:600; font-size:12.5px; }
.link:hover { text-decoration:underline; }
.raw { font:11.5px/1.55 var(--font-mono); white-space:pre-wrap; overflow-wrap:anywhere; }
</style>
