export const tools = {
  files: { label: "Files", icon: "folder" },
  review: { label: "Review", icon: "forum" },
  pdf: { label: "PDF", icon: "picture_as_pdf" },
  words: { label: "Word count", icon: "format_list_numbered" },
  symbols: { label: "Symbols", icon: "special_character" },
  equations: { label: "Equation builder", icon: "function" },
  citations: { label: "Citations", icon: "format_quote" },
  figures: { label: "Insert figure", icon: "image" },
  references: { label: "Insert reference", icon: "link" },
  table: { label: "Table editor", icon: "table_chart" },
  grammar: { label: "Grammar check", icon: "spellcheck" },
  research: { label: "Research", icon: "neurology" },
  incognito: { label: "Edit incognito", icon: "visibility_off" },
};

export type Tool = keyof typeof tools;
export type Side = "left" | "right";
export const needsOverleaf = (id: Tool) => id === "review" || id === "incognito";
export const sides: Side[] = ["left", "right"];
export const toolIds = Object.keys(tools) as Tool[];

export interface Shortcuts {
  left: Tool[];
  right: Tool[];
  heights: Partial<Record<Side, number>>;
}

export function defaults(): Shortcuts {
  return { left: ["files", "review"], right: ["pdf"], heights: {} };
}

export function loadShortcuts(raw: string | null): Shortcuts {
  if (!raw) return defaults();
  try {
    const saved: Shortcuts = JSON.parse(raw);
    const ids = [...saved.left, ...saved.right];
    if (sides.every(side => Array.isArray(saved[side]) &&
        (saved.heights[side] === undefined || Number.isFinite(saved.heights[side]))) &&
        ids.every(id => toolIds.includes(id)) && new Set(ids).size === ids.length) return saved;
  } catch {
    // A damaged preference should never prevent a project from opening.
  }
  return defaults();
}

export function moveTool(prefs: Shortcuts, tool: Tool, side: Side | "hidden", row = toolIds.length): Shortcuts {
  const next = {
    left: prefs.left.filter(id => id !== tool),
    right: prefs.right.filter(id => id !== tool),
    heights: prefs.heights,
  };
  if (side !== "hidden") next[side].splice(row, 0, tool);
  return next;
}

export const pitch = 52;
const margin = 76;
const minimumPdf = 260;

export function workspace(width: number, height: number, prefs: Shortcuts, open: Tool[], linked: boolean, priority?: Tool) {
  const available = (id: Tool) => linked || !needsOverleaf(id);
  const columns = { left: prefs.left.filter(available), right: prefs.right.filter(available) };
  // Native menu commands can reveal a tool without pinning its shortcut.
  for (const id of open) {
    if (!columns.left.includes(id) && !columns.right.includes(id)) columns[id === "pdf" ? "right" : "left"].push(id);
  }
  const page = Math.min(700, width - 2 * margin);
  const spare = width - page;
  // Size Files and Review once against the centred manuscript, even when overlaid.
  const panelWidth = Math.max(290, Math.min(342, spare / 2 - margin));
  const minimum = (tool: Tool) => tool === "pdf" ? minimumPdf : panelWidth;
  let left = spare / 2;
  if (priority && spare >= 2 * margin + minimum(priority)) {
    const desired = priority === "pdf" ? 660 : panelWidth;
    const other = priority === "pdf" ? panelWidth : minimumPdf;
    // A second column is only useful if the expanded proof is still readable.
    const target = priority === "pdf" ? 500 : minimum(priority);
    const keep = spare >= margin * 2 + target + other ? other : 0;
    const room = Math.max(left, Math.min(margin + desired, spare - margin - keep));
    left = columns.left.includes(priority) ? room : spare - room;
  }

  function column(side: Side) {
    const ids = columns[side];
    const end = height - 100 - (side === "left" ? ids.length : Math.max(0, ids.length - 1)) * pitch;
    const y = Math.max(58, Math.min(end, (prefs.heights[side] ?? 0.23) * height));
    const x = side === "left" ? left - 34 : left + page + 34;
    const available = (side === "left" ? left : spare - left) - margin;
    const outside = priority && ids.includes(priority) && available >= minimum(priority)
      ? priority
      : open.find(id => ids.includes(id) && available >= minimum(id));
    return { side, x, y, end, ids, available, outside, panelWidth };
  }
  return { left, page, columns: sides.map(column) };
}

export function panelPosition(column: ReturnType<typeof workspace>["columns"][number], id: Tool, height: number, expanded: boolean) {
  const outside = column.outside === id;
  const right = (column.side === "right") === outside;
  const desired = id === "pdf" ? (expanded ? 700 : 430) : column.panelWidth;
  const width = outside ? Math.min(desired, column.available) : desired;
  const x = column.x + (right ? 30 : -30 - width);
  const center = column.y + column.ids.indexOf(id) * pitch;
  const top = id === "pdf" ? 14 : Math.max(14, Math.min(center - 74, height - 440));
  return { x, anchor: column.x, top, width, center, right, outside };
}
