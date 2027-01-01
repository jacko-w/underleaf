// The desk's tools, saved shortcuts and geometry. Pure, so every frame can be tested.
// What is open, and how to open it, is in desk.ts.

export type Side = "left" | "right";

interface Spec {
  label: string;
  icon: string;
  /** Where it opens while it has no shortcut. A shortcut takes its tool to its own side. */
  side: Side;
  /** Opens in the popover, this wide, instead of taking a side. */
  popover?: number;
  /** Takes the wide measure. A panel can also ask for it while it shows something long. */
  reading?: boolean;
  /** Needs a project linked to Overleaf. */
  linked?: boolean;
  /** Opens from its own place only, so it can't be kept as a shortcut. */
  fixed?: boolean;
  /** Tools that are tabs of one view keep it mounted between them. */
  view?: "insert";
}

const registry = {
  files: { label: "Files", icon: "folder", side: "left" },
  review: { label: "Review", icon: "forum", side: "left", linked: true },
  sync: { label: "Sync with Overleaf", icon: "sync", side: "left", linked: true },
  search: { label: "Search", icon: "search", side: "left" },
  settings: { label: "Settings", icon: "settings", side: "left" },
  history: { label: "Version history", icon: "history", side: "left" },
  overleaf: { label: "Open from Overleaf", icon: "cloud_download", side: "left", fixed: true },
  pdf: { label: "PDF", icon: "picture_as_pdf", side: "right", reading: true },
  grammar: { label: "Grammar", icon: "spellcheck", side: "right", popover: 312 },
  ask: { label: "Ask", icon: "chat", side: "right" },
  incognito: { label: "Incognito", icon: "visibility_off", side: "right", popover: 288, linked: true },
  figure: { label: "Figure", icon: "image", side: "right", reading: true, fixed: true },
  verify: { label: "Verify paper", icon: "fact_check", side: "right", reading: true },
  export: { label: "Export to Markdown", icon: "download", side: "right" },
  words: { label: "Word count", icon: "format_list_numbered", side: "right", popover: 220 },
  symbols: { label: "Symbols", icon: "special_character", side: "right", view: "insert" },
  equations: { label: "Equation builder", icon: "function", side: "right", view: "insert" },
  citations: { label: "Citations", icon: "format_quote", side: "right", view: "insert" },
  figures: { label: "Insert figure", icon: "add_photo_alternate", side: "right", view: "insert" },
  references: { label: "Insert reference", icon: "link", side: "right", view: "insert" },
  table: { label: "Table editor", icon: "table_chart", side: "right", reading: true, view: "insert" },
} satisfies Record<string, Spec>;

export type Tool = keyof typeof registry;
export const tools: Record<Tool, Spec> = registry;
export const sides: Side[] = ["left", "right"];
export const toolIds = Object.keys(tools) as Tool[];
export const other = (side: Side): Side => side === "left" ? "right" : "left";

// ---------------------------------------------------------------------------
// Saved shortcuts
// ---------------------------------------------------------------------------

export interface Shortcuts {
  left: Tool[];
  right: Tool[];
  heights: Partial<Record<Side, number>>;
}

export function defaults(): Shortcuts {
  return {
    left: ["files", "review", "sync", "search", "settings"],
    right: ["pdf", "grammar", "ask", "incognito"],
    heights: {},
  };
}

/** Ids saved by earlier versions. */
const renamed: Record<string, Tool> = { research: "ask" };

export function loadShortcuts(raw: string | null): Shortcuts {
  if (!raw) return defaults();
  try {
    const saved: Shortcuts = JSON.parse(raw);
    const column = (side: Side) => saved[side].map(id => renamed[id] ?? id);
    const next = { left: column("left"), right: column("right"), heights: saved.heights };
    const ids = [...next.left, ...next.right];
    if (sides.every(side => next.heights[side] === undefined || Number.isFinite(next.heights[side])) &&
        ids.every(id => toolIds.includes(id) && !tools[id].fixed) && new Set(ids).size === ids.length) return next;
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

export function sideOf(prefs: Shortcuts, tool: Tool): Side {
  return sides.find(side => prefs[side].includes(tool)) ?? tools[tool].side;
}

// ---------------------------------------------------------------------------
// Geometry, in CSS pixels
// ---------------------------------------------------------------------------

/** Between two shortcuts, and from the paper to the centre of the nearest one. */
export const pitch = 52;
const railOffset = 34;
/** From the paper to a panel, and from a panel to the window. */
const gap = 62;
export const edge = 12;
const reserve = gap + edge;
/** From here both sides can stay open. */
export const pairedWidth = 1440;
/** Narrower than this, a reading panel beside the text would be too small to read. */
export const compactWidth = 1328;

/** How a reading panel that is open alone shares the window with the text. */
export type Fit = "auto" | "beside" | "large";

export interface Open {
  left: Tool | null;
  right: Tool | null;
}

export interface Scene extends Open {
  /** Left edge and width of what stands between the rails: the paper, or the panel covering it. */
  start: number;
  span: number;
  /** Panel widths. */
  lw: number;
  rw: number;
  /** The side whose panel has taken the paper's place. */
  cover: Side | null;
}

/** The writing measure. It follows the window only, so opening a tool never re-wraps the text. */
export const paperWidth = (width: number) => Math.min(700, width - 444);

export function measure(width: number, open: Open, reading: (tool: Tool) => boolean, fit: Fit = "auto"): Scene {
  const { left, right } = open;
  const paper = paperWidth(width);
  const standard = Math.min(360, Math.max(296, (width - 848) / 2));
  const free = width - paper - 2 * reserve;
  const wideLeft = !!left && reading(left);
  const wideRight = !!right && reading(right);
  const both = !!left && !!right;
  const alone = !both && (wideLeft || wideRight);
  const covered = alone && (fit === "large" || (fit === "auto" && width < compactWidth));
  const size = covered ? (width >= compactWidth ? 820 : 660)
    : Math.min(660, both ? (wideLeft && wideRight ? free / 2 : free - standard) : free);
  const lw = wideLeft ? size : standard;
  const rw = wideRight ? size : standard;
  const start = covered ? (width - size) / 2 : Math.max(
    left ? reserve + lw : reserve,
    Math.min((width - paper) / 2, width - paper - reserve - (right ? rw : 0)),
  );
  return { left, right, start, span: covered ? size : paper, lw, rw, cover: covered ? (wideLeft ? "left" : "right") : null };
}

/** One panel as it is drawn now. `grown` runs from 0, only its circle, to 1. */
export interface Drawn {
  tool: Tool;
  grown: number;
  covering: boolean;
  /** On its way out, so it no longer takes input. */
  leaving: boolean;
}

export interface Frame {
  start: number;
  span: number;
  lw: number;
  rw: number;
  left: Drawn | null;
  right: Drawn | null;
  /** Opacity of the paper, which a covering panel replaces. */
  paper: number;
}

const ease = (t: number) => t * t * (3 - 2 * t);
const mix = (a: number, b: number, t: number) => t === 1 ? b : a + (b - a) * t;

/** A tool replaced on its side retracts first, then the next one grows. */
function swaps(from: Scene, to: Scene) {
  return sides.some(side => from[side] && to[side] && (from[side] !== to[side] || from.cover !== to.cover));
}
export const duration = (from: Scene, to: Scene) => swaps(from, to) ? 360 : 280;

export function settled(scene: Scene): Frame {
  return between(scene, scene, Infinity);
}

/** The desk `ms` into the move from one scene to the next. */
export function between(from: Scene, to: Scene, ms: number): Frame {
  const t = Math.min(1, ms / duration(from, to));
  const u = ease(t);
  const recover = from.cover !== to.cover;
  const drawn = (side: Side): Drawn | null => {
    const a = from[side];
    const b = to[side];
    if (!a && !b) return null;
    const covering = (scene: Scene) => scene.cover === side;
    if (t === 1) return b && { tool: b, grown: 1, covering: covering(to), leaving: false };
    if (!b) return { tool: a!, grown: 1 - u, covering: covering(from), leaving: true };
    if (!a) return { tool: b, grown: u, covering: covering(to), leaving: false };
    if (a === b && !recover) return { tool: b, grown: 1, covering: covering(to), leaving: false };
    return t < .5
      ? { tool: a, grown: 1 - ease(t * 2), covering: covering(from), leaving: true }
      : { tool: b, grown: ease(t * 2 - 1), covering: covering(to), leaving: false };
  };
  // A panel opens and closes at its own width. Only one that stays changes it.
  const width = (side: Side, key: "lw" | "rw") =>
    !from[side] ? to[key] : !to[side] && t < 1 ? from[key] : mix(from[key], to[key], u);
  return {
    start: mix(from.start, to.start, u),
    span: mix(from.span, to.span, u),
    lw: width("left", "lw"),
    rw: width("right", "rw"),
    left: drawn("left"),
    right: drawn("right"),
    paper: !recover || t === 1 ? Number(!to.cover) : to.cover ? Math.max(0, 1 - u * 3) : Math.max(0, u * 3 - 2),
  };
}

/** Left edge and width of a panel. */
export function panelBox(frame: Frame, side: Side) {
  const width = side === "left" ? frame.lw : frame.rw;
  const covering = frame[side]?.covering;
  const x = side === "left"
    ? (covering ? frame.start : frame.start - width - gap)
    : (covering ? frame.start + frame.span - width : frame.start + frame.span + gap);
  return { x, width };
}

/** Centres of one side's shortcuts. The left rail ends with the button that adds one. */
export function rail(side: Side, count: number, frame: Pick<Frame, "start" | "span">, height: number, share = .23) {
  const last = side === "left" ? count : Math.max(0, count - 1);
  const end = height - 100 - last * pitch;
  // The joined outline needs room above its circle to turn into the panel's corner.
  const y = Math.max(74, Math.min(end, share * height));
  return { x: side === "left" ? frame.start - railOffset : frame.start + frame.span + railOffset, y, end };
}

/**
 * One outline around a shortcut and its panel, for a circle on the left at `y`. It leaves the
 * circle sideways through the gap before the panel spreads to its full height.
 */
export function outline(width: number, height: number, y: number, grown: number) {
  const far = mix(-7, width, grown);
  const near = Math.min(0, far - 21);
  const u = Math.max(0, (far - 21) / (width - 21));
  const top = (y - 21) * (1 - u);
  const low = height - (height - y - 21) * (1 - u);
  const radius = 21 + 3 * u;
  const early = Math.min(1, u * 3);
  const shoulder = 16 * early;
  const corner = 24 * early;
  const path = [
    "M", -28, y - 21, "Q", near, y - 21, near, y - 21 - shoulder,
    "V", top + corner, "Q", near, top, near + corner, top,
    "H", far - radius, "a", radius, radius, 0, 0, 1, radius, radius,
    "V", low - radius, "a", radius, radius, 0, 0, 1, -radius, radius,
    "H", near + corner, "Q", near, low, near, low - corner,
    "V", y + 21 + shoulder, "Q", near, y + 21, -28, y + 21,
    "a", 21, 21, 0, 0, 1, 0, -42, "Z",
  ].join(" ");
  return { path, revealed: u };
}
