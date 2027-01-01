<script setup lang="ts">
import { computed, nextTick, ref, toRefs, watch } from "vue";
import { useDraft } from "../lib/drafts";
import { loadsPackage } from "../lib/references";
import { notify, projectReferences, state } from "../lib/store";
import {
  cellProblem, deleteColumn, deleteRow, escapeLatex, insertColumn, insertRow, MAX_COLUMNS, MAX_ROWS,
  parseTabular, parseTsv, tabularSource, withLines, type Align, type Lines, type Table,
} from "../lib/table";
import { figureProblem } from "../lib/writing";
import Btn from "./Btn.vue";
import Dropdown from "./Dropdown.vue";
import Icon from "./Icon.vue";
import MenuItem from "./MenuItem.vue";

const props = defineProps<{ name: string; editing: { source: string; indent: string } | null; inside: boolean }>();
const emit = defineEmits<{ insert: [block: string]; replace: [text: string]; discard: []; back: []; dirty: [value: boolean] }>();

const parsed = props.editing && parseTabular(props.editing.source);
const reason = parsed && "reason" in parsed ? parsed.reason : "";
/** `opening` is how it looked before any edit. */
const draft = useDraft(props.name, () => ({
  table: (parsed && "table" in parsed ? parsed.table : {
    align: ["l", "l", "l"], bars: [0, 0, 0, 0],
    rows: Array.from({ length: 3 }, () => ["", "", ""]), rules: [[], [], [], []],
  }) as Table,
  lines: (props.editing ? "keep" : "booktabs") as Lines,
  caption: "", placement: "htbp", label: undefined as string | undefined, opening: "",
}));
const table = draft.value.table;
const { lines, caption, placement, label: editedLabel } = toRefs(draft.value);
const output = computed(() => withLines(table, lines.value));

const alignments: Record<Align, { icon: string; label: string; css: "left" | "center" | "right"; next: Align }> = {
  l: { icon: "format_align_left", label: "left", css: "left", next: "c" },
  c: { icon: "format_align_center", label: "centre", css: "center", next: "r" },
  r: { icon: "format_align_right", label: "right", css: "right", next: "l" },
};

const labels = new Set(projectReferences().labels.map(label => label.key));
const suggestion = computed(() => {
  const stem = caption.value.toLowerCase().replace(/\\[a-z]+/g, " ")
    .replace(/[^\p{L}\p{N}]+/gu, "-").replace(/^-|-$/g, "").slice(0, 30);
  const base = "tab:" + (stem || "table");
  let label = base;
  for (let n = 2; labels.has(label); n++) label = `${base}-${n}`;
  return label;
});
const label = computed({
  get: () => editedLabel.value ?? suggestion.value,
  set: value => { editedLabel.value = value; },
});

const snapshot = () => JSON.stringify([output.value, caption.value, label.value, placement.value]);
draft.value.opening ||= snapshot();
const changed = computed(() => snapshot() !== draft.value.opening);
watch(changed, value => emit("dirty", value), { immediate: true });

const badCell = computed(() => {
  for (const [r, row] of table.rows.entries()) {
    for (const [c, cell] of row.entries()) {
      const why = cellProblem(cell);
      if (why) return `Row ${r + 1}, column ${c + 1}: ${why}`;
    }
  }
  return "";
});
const problem = computed(() => badCell.value || (props.editing ? "" : figureProblem(
  { path: "", width: 100, placement: placement.value, caption: caption.value, label: label.value }, labels, props.inside,
)));
const needsBooktabs = computed(() => output.value.rules.flat().some(rule => /top|mid|bottom/.test(rule)) &&
  !loadsPackage(Object.values(state.texts), "booktabs"));

function submit() {
  if ((props.editing && !changed.value) || problem.value) return;
  if (props.editing) return emit("replace", tabularSource(output.value, props.editing.indent));
  const text = caption.value.trim();
  emit("insert", [
    "\\begin{table}[" + placement.value + "]",
    "\t\\centering",
    "\t" + tabularSource(output.value, "\t"),
    ...(text ? ["\t\\caption{" + text + "}"] : []),
    // A label without a caption would point at the section instead.
    ...(text && label.value ? ["\t\\label{" + label.value + "}"] : []),
    "\\end{table}",
  ].join("\n"));
}

const grid = ref<HTMLElement>();
function focusCell(row: number, column: number) {
  grid.value?.querySelector<HTMLInputElement>(`[data-cell="${row}-${column}"]`)?.focus();
}

function onKey(event: KeyboardEvent, row: number, column: number) {
  if (event.isComposing) return;
  if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
  const step = event.key === "ArrowUp" ? -1 : event.key === "ArrowDown" || event.key === "Enter" ? 1 : 0;
  if (!step) return;
  event.preventDefault();
  focusCell(row + step, column);
}

function onPaste(event: ClipboardEvent, row: number, column: number) {
  const text = event.clipboardData?.getData("text/plain") ?? "";
  if (!/[\t\n]/.test(text)) return;
  const values = parseTsv(text);
  if (values.length === 1 && values[0].length === 1 && !/\n./.test(text)) return;
  event.preventDefault();
  if (row + values.length > MAX_ROWS || column + values[0].length > MAX_COLUMNS) {
    notify(`Tables are limited to ${MAX_ROWS} rows and ${MAX_COLUMNS} columns.`, "error");
    return;
  }
  while (table.rows.length < row + values.length) insertRow(table, table.rows.length);
  while (table.align.length < column + values[0].length) insertColumn(table, table.align.length);
  values.forEach((cells, r) => cells.forEach((cell, c) => { table.rows[row + r][column + c] = escapeLatex(cell); }));
  void nextTick(() => focusCell(row, column));
}
</script>

<template>
  <template v-if="reason">
    <p class="mb-3">{{ reason }}</p>
    <Btn @click="emit('back')">Back to source</Btn>
  </template>
  <div v-else @keydown.meta.enter.prevent="submit" @keydown.ctrl.enter.prevent="submit">
    <p class="mb-2 text-surface-muted">Cells are LaTeX. Pasted tables are escaped.</p>
    <div ref="grid" class="max-h-[45vh] overflow-auto p-0.5">
      <table class="w-full">
        <thead>
          <tr>
            <th />
            <th v-for="(align, c) in table.align" :key="c" class="pb-1">
              <div class="flex items-center justify-center gap-1">
                <button class="rounded p-1 hover:bg-sidebar-hover" :aria-label="`Column ${c + 1} aligned ${alignments[align].label}`"
                  :title="`Aligned ${alignments[align].label}`" @click="table.align[c] = alignments[align].next">
                  <Icon :name="alignments[align].icon" :size="16" />
                </button>
                <Dropdown label="Column actions" :width="192">
                  <template #trigger="{ toggle }">
                    <button class="rounded p-1 hover:bg-sidebar-hover" :aria-label="`Column ${c + 1} actions`" @click="toggle">
                      <Icon name="more_horiz" :size="16" />
                    </button>
                  </template>
                  <MenuItem :disabled="table.align.length >= MAX_COLUMNS" @select="insertColumn(table, c)">Insert left</MenuItem>
                  <MenuItem :disabled="table.align.length >= MAX_COLUMNS" @select="insertColumn(table, c + 1)">Insert right</MenuItem>
                  <MenuItem danger :disabled="table.align.length === 1" @select="deleteColumn(table, c)">Delete column</MenuItem>
                </Dropdown>
              </div>
            </th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="(row, r) in table.rows" :key="r">
            <th class="w-8">
              <Dropdown label="Row actions" :width="192">
                <template #trigger="{ toggle }">
                  <button class="rounded p-1 hover:bg-sidebar-hover" :aria-label="`Row ${r + 1} actions`" @click="toggle">
                    <Icon name="more_vert" :size="16" />
                  </button>
                </template>
                <MenuItem :disabled="table.rows.length >= MAX_ROWS" @select="insertRow(table, r)">Insert above</MenuItem>
                <MenuItem :disabled="table.rows.length >= MAX_ROWS" @select="insertRow(table, r + 1)">Insert below</MenuItem>
                <MenuItem danger :disabled="table.rows.length === 1" @select="deleteRow(table, r)">Delete row</MenuItem>
              </Dropdown>
            </th>
            <td v-for="(_, c) in row" :key="c" class="p-0.5">
              <input v-model="table.rows[r][c]" :data-cell="`${r}-${c}`" :aria-label="`Row ${r + 1}, column ${c + 1}`"
                class="w-full min-w-24 rounded-lg bg-[var(--field)] px-2 py-1.5" :style="{ textAlign: alignments[table.align[c]].css }"
                spellcheck="false" autocomplete="off" @keydown="onKey($event, r, c)" @paste="onPaste($event, r, c)" />
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <label class="mt-3 flex items-center justify-between">Lines
      <select v-model="lines">
        <option v-if="editing" value="keep">Keep current</option>
        <option value="booktabs">Booktabs</option>
        <option value="grid">Grid</option>
        <option value="none">None</option>
      </select>
    </label>
    <p v-if="needsBooktabs" class="mt-1 text-surface-muted">Requires booktabs in your preamble.</p>
    <p v-if="editing" class="mt-2 text-surface-muted">The caption and surroundings stay as they are.</p>
    <template v-else>
      <textarea v-model="caption" rows="2" class="mt-2" aria-label="Caption" placeholder="Caption (LaTeX)" />
      <label class="mt-2 flex items-center gap-3">Label
        <input v-model="label" aria-label="Table label" class="min-w-0 flex-1" />
      </label>
      <p v-if="!caption.trim()" class="mt-1 text-surface-muted">The label is added only with a caption.</p>
      <label class="mt-2 flex items-center justify-between">Placement
        <select v-model="placement">
          <option value="htbp">Automatic</option>
          <option value="h">Here</option>
          <option value="t">Top</option>
          <option value="b">Bottom</option>
          <option value="p">Own page</option>
        </select>
      </label>
    </template>
    <div class="mt-3 flex items-center justify-between gap-3">
      <span class="mr-auto text-surface-muted">{{ problem }}</span>
      <Btn v-if="changed" @click="emit('discard')">Discard</Btn>
      <Btn variant="primary" :disabled="(!!editing && !changed) || !!problem" @click="submit">{{ editing ? "Update table" : "Insert table" }}</Btn>
    </div>
  </div>
</template>
