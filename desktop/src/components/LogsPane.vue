<script setup lang="ts">
// Overleaf's "Logs and output files" pane: clickable errors, warnings and typesetting issues.
import { computed, ref, watch } from "vue";
import type { Diagnostic } from "../lib/ipc";
import { ipc } from "../lib/ipc";
import { allFiles, compile, diagnostics, gotoLocation, recompileFromScratch, state } from "../lib/store";
import { useHost } from "../lib/host";
import { hintFor, type LogHint } from "../lib/latex";
import { ENGINE_LABELS } from "../lib/ipc";
import Icon from "./Icon.vue";

const d = computed(() => diagnostics());
const compact = useHost().kind === "panel";
const rawLog = ref("");
const groups = computed(() => {
  const main = state.mainDocument ? state.texts[state.mainDocument] ?? "" : "";
  const files = allFiles(state.tree);
  const engine = state.result?.engine ?? state.engine;
  const attach = (items: Diagnostic[]) =>
    items.map((item) => ({ item, hint: hintFor(item.message, engine, main, files) }));
  return [
    { key: "error", label: "Error", items: attach(d.value.errors), icon: "error", head: "text-danger" },
    { key: "warning", label: "Warning", items: attach(d.value.warnings), icon: "warning", head: "text-surface-fg" },
    { key: "bad_box", label: "Typesetting", items: attach(d.value.badBoxes), icon: "info", head: "text-info" },
  ];
});
const total = computed(() => d.value.errors.length + d.value.warnings.length + d.value.badBoxes.length);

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
</script>

<template>
  <div class="flex h-full flex-col" :class="compact ? 'bg-[var(--panel)]' : 'bg-surface text-surface-fg'">
    <div v-if="compact" class="px-1 pt-2">
      <button class="panel-back" title="Close logs" @click="state.ui.showLogs = false"><Icon name="chevron_left" :size="19" />Logs</button>
    </div>
    <div v-else class="flex h-10 shrink-0 items-center gap-2 border-b border-surface-border px-4">
      <h3 class="text-[14px] font-semibold">Logs</h3>
      <span v-if="state.result" class="text-[12px] text-surface-muted">
        {{ state.result.engine }} · {{ (state.result.duration_ms / 1000).toFixed(1) }}s
      </span>
      <div class="flex-1" />
      <button class="rounded p-1 text-surface-muted hover:bg-surface-hover" title="Close logs" @click="state.ui.showLogs = false">
        <Icon name="close" :size="18" />
      </button>
    </div>

    <div class="min-h-0 flex-1 space-y-3 overflow-auto p-4" :class="{ 'pb-24': compact }">
      <div v-if="state.compiling" class="flex items-center gap-2 text-[13px] text-surface-muted">
        <Icon name="progress_activity" class="spin" :size="18" /> Compiling…
      </div>

      <div v-if="state.compileError" class="overflow-hidden rounded-xl bg-sidebar-hover">
        <div class="flex items-center gap-2 px-3 py-2 text-[13px] font-semibold text-danger">
          <Icon name="error" :size="18" /> Compilation could not start
        </div>
        <p class="px-3 py-2 text-[13px]">{{ state.compileError }}</p>
      </div>

      <template v-if="state.result">
        <div
          v-if="!state.result.success"
          class="flex items-start gap-2 rounded bg-danger-light px-3 py-2.5 text-[13px]"
        >
          <Icon name="report" :size="18" class="text-danger" />
          <div v-if="state.result.pdf_path">
            <p class="font-semibold">Compiled with errors.</p>
            <p class="text-surface-muted">The PDF was produced anyway, but some content may be missing or wrong.</p>
          </div>
          <div v-else>
            <p class="font-semibold">This project did not compile.</p>
            <p class="text-surface-muted">
              {{ state.pdfData ? "Showing the last successfully compiled PDF. " : "" }}Fix the errors below and recompile.
            </p>
          </div>
        </div>
        <div v-else-if="!total" class="flex items-center gap-2 rounded bg-accent-light px-3 py-2.5 text-[13px]">
          <Icon name="check_circle" :size="18" class="text-accent" /> No errors or warnings. Nice!
        </div>

        <template v-for="g in groups" :key="g.key">
          <article v-for="({ item, hint }, i) in g.items" :key="`${g.key}-${i}`">
            <button
              class="block w-full overflow-hidden rounded-xl text-left hover:bg-sidebar-hover"
              :title="item.line ? 'Go to this line' : 'Open file'"
              @click="gotoLocation(item.file, item.line)"
            >
              <div class="flex items-center gap-2 px-3 py-1.5 text-[13px] font-semibold" :class="g.head">
                <Icon :name="g.icon" :size="17" />
                <span class="flex-1 truncate">{{ g.label }}</span>
                <span class="min-w-0 max-w-[65%] truncate text-surface-muted text-[12px] font-normal underline-offset-2 opacity-90 hover:underline">{{ location(item) }}</span>
              </div>
              <p class="px-3 py-2 font-mono text-[12px] break-words whitespace-pre-wrap">{{ item.message }}</p>
            </button>
            <div
              v-if="hint"
              class="mx-3 mb-2.5 flex items-start gap-2 rounded-lg bg-sidebar-hover px-3 py-2 text-[12.5px] leading-snug"
              @click.stop
            >
              <Icon name="lightbulb" :size="17" class="text-info" />
              <div class="flex-1">
                <p>{{ hint.text }}</p>
                <button
                  v-if="hint.switchTo"
                  class="mt-1.5 rounded-lg px-3 py-1 text-[12px] font-semibold text-accent hover:underline"
                  @click="switchEngine(hint.switchTo)"
                >
                  Switch to {{ ENGINE_LABELS[hint.switchTo] }} and recompile
                </button>
              </div>
            </div>
          </article>
        </template>
      </template>

      <p v-if="!state.result && !state.compileError && !state.compiling" class="text-[13px] text-surface-muted">
        No compile output yet. Click Recompile to build the PDF.
      </p>

      <div v-if="state.result" class="flex flex-wrap gap-2 pt-1">
        <button
          class="rounded-full px-3 py-1 text-[12.5px] font-semibold hover:bg-sidebar-hover"
          @click="state.ui.showRawLog = !state.ui.showRawLog"
        >
          {{ state.ui.showRawLog ? "Hide raw logs" : "View raw logs" }}
        </button>
        <button
          class="rounded-full px-3 py-1 text-[12.5px] font-semibold hover:bg-sidebar-hover"
          @click="recompileFromScratch()"
        >
          Clear cached files
        </button>
        <button
          class="rounded-full px-3 py-1 text-[12.5px] font-semibold hover:bg-sidebar-hover"
          @click="compile()"
        >
          Recompile
        </button>
      </div>
      <pre
        v-if="state.ui.showRawLog"
        class="max-h-[60vh] overflow-auto rounded border border-surface-border bg-surface-hover p-3 font-mono text-[11.5px] leading-snug whitespace-pre-wrap"
        >{{ rawLog }}</pre
      >
    </div>
  </div>
</template>
