// What is open, and the only way to open it.
//
// One panel on each side, one popover (overlay.ts), and in the Classic layout one dialog. Circles,
// the menu bar, keys and links in the text all go through here:
//
//   openTool("sync")                  on its own side, or in the popover if it is a small tool
//   openTool("grammar", { anchor })   a popover beside something other than its shortcut
//   toggleTool(id) / closeTool(id) / isOpen(id) / clearDesk()
//   openSettings("ai")                a page of Settings
//   showSource()                      makes sure the text is visible, before pointing at it
//   setBadge("review", 7, "7 open comments")   a count on its circle; 0 hides it
//
// To add a tool, describe it in layers.ts and give it a component in components/toolViews.ts.
// The component's root is <Panel> (see components/Panel.vue), which fits the same content into a
// side panel, the popover or a Classic dialog. Keep what someone typed with useDraft() from
// drafts.ts, because any panel can be replaced at any moment.
import { computed, nextTick, reactive, shallowRef } from "vue";
import {
  defaults, loadShortcuts, measure, other, pairedWidth, settled, sideOf, sides, tools,
  type Fit, type Frame, type Shortcuts, type Side, type Tool,
} from "./layers";
import { closePopover, deciding, openPopover, popover, type Anchor } from "./overlay";
import { editorBridge, state, type Layout } from "./state";
import { readStored, writeStored } from "./storage";

export const desk = reactive({
  left: null as Tool | null,
  right: null as Tool | null,
  /** The side opened last, which Escape closes first. */
  last: null as Side | null,
  /** The tool a compact PDF took the place of. It returns when the PDF closes. */
  folded: null as Tool | null,
  /** What an open figure took the place of. Closing the figure brings it back. */
  before: null as null | { same: Tool | null; far: Tool | null; folded: Tool | null; fit: Fit },
  fit: "auto" as Fit,
  /** The Classic layout's one dialog. */
  dialog: null as Tool | null,
  /** The last Insert tab. */
  insert: "symbols" as Tool,
  /** Panels that asked for the other width while they show something long or short. */
  reading: {} as Partial<Record<Tool, boolean>>,
  badges: {} as Partial<Record<Tool, { count: number; label: string }>>,
  prefs: loadShortcuts(readStored("layers")),
  width: globalThis.innerWidth || pairedWidth,
  height: globalThis.innerHeight || 900,
});

/** Layers, and the projects screen in either layout. Classic keeps its own columns and dialogs. */
export const onDesk = computed(() => !state.info || state.ui.layers);

/** Where everything ends up. */
export const scene = computed(() =>
  measure(desk.width, desk, id => desk.reading[id] ?? !!tools[id].reading, desk.fit));
/** Where everything is drawn now. LayerDesk.vue moves it to the scene. */
export const frame = shallowRef<Frame>(settled(scene.value));

const linked = () => !!state.info?.overleafName;
/** Whether the open project, or the projects screen, can use a tool at all. */
export function available(id: Tool) {
  if (!state.info) return id === "settings" || id === "overleaf";
  return id !== "overleaf" && (!tools[id].linked || linked());
}

// ---------------------------------------------------------------------------
// Anchors: each part of the desk reports its element, so nothing has to look for one.
// ---------------------------------------------------------------------------

const places = new Map<string, HTMLElement>();
/** A template ref: `:ref="setPlace('words')"`. Circles are `circle:<tool>` and panels `panel:<side>`. */
export function setPlace(name: string) {
  let mine: unknown;
  return (el: unknown) => {
    if (el) places.set(name, (mine = el) as HTMLElement);
    else if (places.get(name) === mine) places.delete(name);
  };
}
export const place = (name: string) => places.get(name);

/** What a tool's popover belongs to: its circle, its own place on the page, or the title. */
const home = (id: Tool): Anchor => () => place(`circle:${id}`) ?? place(id) ?? place("title");

// ---------------------------------------------------------------------------
// Opening and closing
// ---------------------------------------------------------------------------

export interface OpenOptions {
  /** What a popover belongs to, if not its circle. */
  anchor?: Anchor;
  fit?: Fit;
  /** Leaves the caret where it is. */
  quiet?: boolean;
}

export const sideNow = (id: Tool) => sides.find(side => desk[side] === id);

export function isOpen(id: Tool): boolean {
  if (popover.value?.base.tool === id) return true;
  if (onDesk.value) return !!sideNow(id);
  switch (id) {
    case "files": return !state.ui.sidebarCollapsed && !state.ui.showReview && !state.ui.researchOpen;
    case "review": return state.ui.showReview;
    case "ask": return state.ui.researchOpen;
    case "pdf": return state.ui.layout !== "editor";
    default: return desk.dialog === id;
  }
}

export function openTool(id: Tool, options: OpenOptions = {}) {
  if (deciding.value || !available(id)) return;
  if (tools[id].view) desk.insert = id;
  if (!onDesk.value) return setClassic(id, true);
  const { popover: width, label } = tools[id];
  if (width) {
    showSource();
    return openPopover({ id, tool: id, label, width, anchor: options.anchor ?? home(id), quiet: options.quiet });
  }
  closePopover();
  const side = sideOf(desk.prefs, id);
  const far = other(side);
  if (desk[side] === id) {
    if (options.fit) desk.fit = options.fit;
    return focusPanel(side, options.quiet);
  }
  const displaced = desk.width < pairedWidth || id === "figure" ? desk[far] : null;
  // A figure is a large look at something: it has the window, and what it displaced comes back.
  // Another tool on its side ends that.
  if (id === "figure") desk.before = { same: desk[side], far: displaced, folded: desk.folded, fit: desk.fit };
  else if (desk[side] === "figure") desk.before = null;
  // Otherwise only the PDF gives a tool its place back. Any other choice is meant to stay.
  desk.folded = id === "pdf" ? displaced : null;
  if (displaced) desk[far] = null;
  desk[side] = id;
  desk.last = side;
  desk.fit = options.fit ?? "auto";
  focusPanel(side, options.quiet);
}

export function closeTool(id: Tool) {
  if (popover.value?.base.tool === id) return closePopover(true);
  if (!onDesk.value) return setClassic(id, false);
  const side = sideNow(id);
  if (!side) return;
  // WebKit takes the focus off the panel when its circle is clicked, without giving it to the circle.
  const focused = place(`panel:${side}`)?.contains(document.activeElement) || document.activeElement === document.body;
  desk[side] = null;
  if (id === "pdf" && desk.folded) desk[sideOf(desk.prefs, desk.folded)] = desk.folded;
  desk.folded = null;
  desk.fit = "auto";
  const before = id === "figure" ? desk.before : null;
  if (before) {
    desk[side] = before.same;
    if (before.far && !desk[other(side)]) desk[other(side)] = before.far;
    desk.folded = before.folded;
    desk.fit = before.fit;
  }
  desk.before = null;
  const restored = desk[side] ? side : before?.far ? other(side) : null;
  desk.last = restored ?? sides.find(s => desk[s]) ?? null;
  if (!focused) return;
  if (restored) return focusPanel(restored);
  const circle = desk.prefs[side].includes(id) && place(`circle:${id}`);
  if (circle) circle.focus({ preventScroll: true });
  else void nextTick(() => editorBridge.focus?.());
}

export function toggleTool(id: Tool, options?: OpenOptions) {
  if (isOpen(id)) closeTool(id);
  else openTool(id, options);
}

/** Closes everything and gives the caret back. Drafts stay. */
export function clearDesk() {
  closePopover();
  Object.assign(desk, { left: null, right: null, last: null, folded: null, before: null, fit: "auto" });
  void nextTick(() => editorBridge.focus?.());
}

/** Another project: nothing of this one stays open. */
export function resetDesk() {
  closePopover();
  Object.assign(desk, { left: null, right: null, last: null, folded: null, before: null, fit: "auto", dialog: null, reading: {}, badges: {} });
  state.ui.showReview = state.ui.researchOpen = state.ui.showLogs = false;
}

/** Changes between Layers and Classic. */
export function setLayers(on: boolean) {
  resetDesk();
  state.ui.layers = on;
  state.ui.showOutline = !on;
  state.ui.sidebarCollapsed = false;
  state.ui.layout = "split";
  writeStored("layerMode", String(on));
}

let waiting: Side | null = null;
function focusPanel(side: Side, quiet?: boolean) {
  waiting = quiet ? null : side;
  void nextTick(giveFocus);
}
/** A panel that replaces another is drawn halfway through the move, and can only then be focused. */
export function giveFocus() {
  const drawn = waiting && frame.value[waiting];
  const panel = place(`panel:${waiting}`);
  if (!drawn || !panel || drawn.leaving || drawn.tool !== desk[waiting!]) return;
  waiting = null;
  if (!panel.contains(document.activeElement)) panel.focus({ preventScroll: true });
}

/** Settings, on one of its pages. */
export function openSettings(tab: typeof state.ui.settingsTab = "index") {
  state.ui.settingsTab = tab;
  openTool("settings");
}

/** Brings the text back from under a covering panel, keeping that panel beside it. */
export function showSource() {
  if (!onDesk.value) {
    if (state.ui.layout === "pdf") state.ui.layout = "split";
  } else if (scene.value.cover) desk.fit = "beside";
}

export function setBadge(id: Tool, count: number, label = "") {
  if (count) desk.badges[id] = { count, label };
  else delete desk.badges[id];
}

/** Used by Panel.vue. Leaving it undefined goes back to the tool's own width. */
export function setReading(id: Tool, reading?: boolean) {
  if (reading === undefined) delete desk.reading[id];
  else desk.reading[id] = reading;
}

// ---------------------------------------------------------------------------
// Steps back
// ---------------------------------------------------------------------------

const backs = new Map<Tool, () => void>();
/** Used by Panel.vue while a tool shows a nested step. */
export function setBack(id: Tool, back: () => void) {
  backs.set(id, back);
  return () => { if (backs.get(id) === back) backs.delete(id); };
}

/** Escape on the desk: a step back in the focused panel, or else the last one, then close it. */
export function leavePanel(): boolean {
  if (!onDesk.value) return false;
  const side = sides.find(s => place(`panel:${s}`)?.contains(document.activeElement)) ?? desk.last;
  const id = side && desk[side];
  if (!id) return false;
  const back = backs.get(id);
  if (back) back();
  else closeTool(id);
  return true;
}

// ---------------------------------------------------------------------------
// The window and saved shortcuts
// ---------------------------------------------------------------------------

export function resizeDesk(width: number, height: number) {
  desk.width = width;
  desk.height = height;
  if (width >= pairedWidth || !desk.left || !desk.right) return;
  const far = other(desk.last ?? "left");
  if (desk[desk.last ?? "left"] === "pdf") desk.folded = desk[far];
  desk[far] = null;
}

export function savePrefs(prefs: Shortcuts = desk.prefs) {
  desk.prefs = prefs;
  writeStored("layers", JSON.stringify(prefs));
  // A panel goes where its circle went.
  for (const side of sides) {
    const id = desk[side];
    const now = id && sideOf(prefs, id);
    if (!id || !now || now === side) continue;
    desk[side] = null;
    desk[now] = id;
    desk.last = now;
  }
}
export const resetPrefs = () => savePrefs(defaults());

// ---------------------------------------------------------------------------
// Classic: its columns are flags of their own, and the rest shares one dialog.
// ---------------------------------------------------------------------------

/** Review and Ask take the sidebar's place, the one opened last. */
export const panelInSidebar = () => state.ui.showReview || state.ui.researchOpen;

function setClassic(id: Tool, open: boolean) {
  const ui = state.ui;
  if (id === "pdf") ui.layout = open ? (ui.layout === "editor" ? "split" : ui.layout) : "editor";
  else if (id === "files" || id === "review" || id === "ask") {
    ui.showReview = id === "review" && open;
    ui.researchOpen = id === "ask" && open;
    if (id === "files") ui.sidebarCollapsed = !open;
  } else if (open) desk.dialog = id;
  else if (desk.dialog === id) desk.dialog = null;
}

// ---------------------------------------------------------------------------
// The View menu
// ---------------------------------------------------------------------------

export function toggleOutline() {
  const show = !isOpen("files") || !state.ui.showOutline;
  openTool("files");
  state.ui.showOutline = show;
}

export function toggleLogs() {
  state.ui.showLogs = !(state.ui.showLogs && isOpen("pdf"));
  if (state.ui.showLogs) openTool("pdf");
}

export const layoutNow = (): Layout =>
  !onDesk.value ? state.ui.layout : !sideNow("pdf") ? "editor" : scene.value.cover ? "pdf" : "split";

export function setLayout(layout: Layout) {
  if (!onDesk.value) state.ui.layout = layout;
  else if (layout === "editor") closeTool("pdf");
  else openTool("pdf", { fit: layout === "pdf" ? "large" : "beside" });
}
