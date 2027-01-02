<script setup lang="ts">
import { computed, nextTick, onActivated, ref, toRefs, watch } from "vue";
import { useDraft } from "../lib/drafts";
import { useHost } from "../lib/host";
import { loadsPackage } from "../lib/references";
import { notify, projectReferences, state } from "../lib/store";
import {
  cellProblem, deleteColumn, deleteRow, escapeLatex, insertColumn, insertRow, MAX_COLUMNS, MAX_ROWS,
  moveColumn, moveRow, parseTabular, parseTsv, tabularSource, withLines, type Align, type Lines, type Table,
} from "../lib/table";
import { figureProblem } from "../lib/writing";
import Btn from "./Btn.vue";
import Dropdown from "./Dropdown.vue";
import Icon from "./Icon.vue";
import MenuItem from "./MenuItem.vue";
import MenuSection from "./MenuSection.vue";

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
/** The first row reads as a header where a rule sets it apart. */
const header = computed(() => output.value.rules[1]?.includes("\\midrule"));

const alignments: Record<Align, { name: string; css: "left" | "center" | "right" }> = {
  l: { name: "Align left", css: "left" },
  c: { name: "Align centre", css: "center" },
  r: { name: "Align right", css: "right" },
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

// --- The grid ---------------------------------------------------------------

const grid = ref<HTMLElement>();
/** Opening the options keeps the button that finishes the table in view. */
const finish = ref<HTMLElement>();
/** The cell last typed in, which the Row and Column menus act on. */
const at = ref({ row: 0, column: 0 });
const row = computed(() => Math.min(at.value.row, table.rows.length - 1));
const column = computed(() => Math.min(at.value.column, table.align.length - 1));

function focusCell(row: number, column: number) {
  grid.value?.querySelector<HTMLInputElement>(`[data-cell="${row}-${column}"]`)?.focus();
}
/** Changes the shape, then goes back into the grid at the cell named. */
function reshape(change: () => void, toRow = row.value, toColumn = column.value) {
  change();
  at.value = { row: toRow, column: toColumn };
  void nextTick(() => focusCell(row.value, column.value));
}

function onKey(event: KeyboardEvent, r: number, c: number) {
  if (event.isComposing || event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
  const step = event.key === "ArrowUp" ? -1 : event.key === "ArrowDown" || event.key === "Enter" ? 1 : 0;
  if (!step) return;
  event.preventDefault();
  // Return in the last row starts another.
  if (event.key === "Enter" && r === table.rows.length - 1 && table.rows.length < MAX_ROWS) {
    return reshape(() => insertRow(table, r + 1), r + 1, c);
  }
  focusCell(r + step, c);
}

function onPaste(event: ClipboardEvent, r: number, c: number) {
  const text = event.clipboardData?.getData("text/plain") ?? "";
  if (!/[\t\n]/.test(text)) return;
  const values = parseTsv(text);
  if (values.length === 1 && values[0].length === 1 && !/\n./.test(text)) return;
  event.preventDefault();
  if (r + values.length > MAX_ROWS || c + values[0].length > MAX_COLUMNS) {
    notify(`Tables are limited to ${MAX_ROWS} rows and ${MAX_COLUMNS} columns.`, "error");
    return;
  }
  while (table.rows.length < r + values.length) insertRow(table, table.rows.length);
  while (table.align.length < c + values[0].length) insertColumn(table, table.align.length);
  values.forEach((cells, y) => cells.forEach((cell, x) => { table.rows[r + y][c + x] = escapeLatex(cell); }));
  void nextTick(() => focusCell(r, c));
}

const classic = useHost().kind === "dialog";
// It also opens because the caret moved into a table, or after inserting one. Neither may take the
// caret away, so this looks once the text has had its focus back.
onActivated(() => void nextTick(() => {
  if (classic || !document.activeElement?.closest(".cm-editor")) focusCell(row.value, column.value);
}));
</script>

<template>
  <template v-if="reason">
    <p class="note">{{ reason }} Edit it in the text.</p>
    <div class="panel-actions"><Btn @click="emit('back')">Back to source</Btn></div>
  </template>
  <div v-else @keydown.meta.enter.prevent="submit" @keydown.ctrl.enter.prevent="submit">
    <div ref="grid" class="sheet">
      <table>
        <tbody>
          <tr v-for="(cells, r) in table.rows" :key="r" :class="{ header: header && !r }">
            <td v-for="(_, c) in cells" :key="c">
              <input v-model="table.rows[r][c]" :data-cell="`${r}-${c}`" :aria-label="`Row ${r + 1}, column ${c + 1}`"
                :style="{ textAlign: alignments[table.align[c]].css }" spellcheck="false" autocomplete="off"
                @focus="at = { row: r, column: c }" @keydown="onKey($event, r, c)" @paste="onPaste($event, r, c)" />
            </td>
          </tr>
        </tbody>
      </table>
    </div>

    <div class="shape">
      <Dropdown label="Row actions" :width="190">
        <template #trigger="{ toggle, open }">
          <button aria-haspopup="menu" :aria-expanded="open" @click="toggle">Row<Icon name="expand_more" :size="15" /></button>
        </template>
        <MenuSection :title="`Row ${row + 1}`">
          <MenuItem :disabled="table.rows.length >= MAX_ROWS" @select="reshape(() => insertRow(table, row))">Insert above</MenuItem>
          <MenuItem :disabled="table.rows.length >= MAX_ROWS" @select="reshape(() => insertRow(table, row + 1), row + 1)">Insert below</MenuItem>
          <MenuItem :disabled="!row" @select="reshape(() => moveRow(table, row, -1), row - 1)">Move up</MenuItem>
          <MenuItem :disabled="row === table.rows.length - 1" @select="reshape(() => moveRow(table, row, 1), row + 1)">Move down</MenuItem>
          <MenuItem danger :disabled="table.rows.length === 1" @select="reshape(() => deleteRow(table, row))">Delete row</MenuItem>
        </MenuSection>
      </Dropdown>
      <Dropdown label="Column actions" :width="190">
        <template #trigger="{ toggle, open }">
          <button aria-haspopup="menu" :aria-expanded="open" @click="toggle">Column<Icon name="expand_more" :size="15" /></button>
        </template>
        <MenuSection :title="`Column ${column + 1}`">
          <MenuItem v-for="(align, id) in alignments" :key="id" :checked="table.align[column] === id"
            @select="reshape(() => { table.align[column] = id })">{{ align.name }}</MenuItem>
        </MenuSection>
        <MenuSection divider>
          <MenuItem :disabled="table.align.length >= MAX_COLUMNS" @select="reshape(() => insertColumn(table, column))">Insert left</MenuItem>
          <MenuItem :disabled="table.align.length >= MAX_COLUMNS" @select="reshape(() => insertColumn(table, column + 1), row, column + 1)">Insert right</MenuItem>
          <MenuItem :disabled="!column" @select="reshape(() => moveColumn(table, column, -1), row, column - 1)">Move left</MenuItem>
          <MenuItem :disabled="column === table.align.length - 1" @select="reshape(() => moveColumn(table, column, 1), row, column + 1)">Move right</MenuItem>
          <MenuItem danger :disabled="table.align.length === 1" @select="reshape(() => deleteColumn(table, column))">Delete column</MenuItem>
        </MenuSection>
      </Dropdown>
    </div>

    <textarea v-if="!editing" v-model="caption" rows="2" aria-label="Caption" placeholder="Caption" />
    <details @toggle="finish?.scrollIntoView({ block: 'nearest' })">
      <summary>Options</summary>
      <label class="row"><span>Lines</span>
        <select v-model="lines" aria-label="Lines">
          <option v-if="editing" value="keep">As they are</option>
          <option value="booktabs">Booktabs</option>
          <option value="grid">Grid</option>
          <option value="none">None</option>
        </select>
      </label>
      <template v-if="!editing">
        <label class="row"><span>Place</span>
          <select v-model="placement" aria-label="Placement">
            <option value="htbp">Automatic</option>
            <option value="h">Here</option>
            <option value="t">Top of page</option>
            <option value="b">Bottom of page</option>
            <option value="p">Own page</option>
          </select>
        </label>
        <label class="row"><span>Label</span><input v-model="label" aria-label="Table label" spellcheck="false" autocomplete="off" /></label>
        <p v-if="!caption.trim()" class="note mt-1.5">Add a caption to keep the label.</p>
      </template>
    </details>
    <p v-if="needsBooktabs" class="note mt-2">Add \usepackage{booktabs} to your preamble.</p>

    <div ref="finish" class="panel-actions">
      <span v-if="problem" class="problem">{{ problem }}</span>
      <Btn v-if="changed" @click="emit('discard')">Discard</Btn>
      <Btn variant="primary" :disabled="(!!editing && !changed) || !!problem" @click="submit">{{ editing ? "Update table" : "Insert table" }}</Btn>
    </div>
  </div>
</template>

<style scoped>
.sheet { overflow-x:auto; margin:0 -3px; padding:1px; }
.sheet table { width:100%; border-collapse:separate; border-spacing:3px; }
.sheet td { min-width:72px; }
.sheet input {
  width:100%; height:34px; padding:0 8px; border-radius:7px; color:var(--ink); background:var(--field); font-size:13px;
  box-shadow:inset 0 0 0 1px color-mix(in srgb, var(--panel-edge) 45%, transparent);
}
.sheet input:focus-visible { outline:2px solid var(--focus); outline-offset:0; }
.sheet tr.header input { font-weight:650; }
.shape { display:flex; justify-content:flex-end; gap:4px; margin:4px 0 12px; }
.shape button { display:flex; height:28px; align-items:center; gap:2px; padding:0 6px 0 10px; border-radius:14px; color:var(--muted-ink); font-size:13px; }
.shape button:is(:hover, [aria-expanded=true]) { color:var(--ink); background:var(--hover); }
</style>
