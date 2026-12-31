// Tree behaviour of the section picker: rows are in document order, nested by level.
import type { SectionRow } from "./exporting";

/** The row and, for a heading, the headings below it that can be selected. */
export function branch(rows: SectionRow[], index: number) {
  const top = rows[index];
  const out = [top];
  for (let i = index + 1; !top.front && i < rows.length && rows[i].level > top.level; i++) out.push(rows[i]);
  return out.filter(row => !row.blocked);
}

export function checkState(rows: SectionRow[], index: number, selected: Set<string>) {
  const ids = branch(rows, index).map(row => row.id);
  const count = ids.filter(id => selected.has(id)).length;
  return { checked: ids.length > 0 && count === ids.length, mixed: count > 0 && count < ids.length };
}

export function toggle(rows: SectionRow[], index: number, selected: Set<string>) {
  const on = !checkState(rows, index, selected).checked;
  const next = new Set(selected);
  for (const row of branch(rows, index)) {
    if (on) next.add(row.id);
    else next.delete(row.id);
  }
  return next;
}
