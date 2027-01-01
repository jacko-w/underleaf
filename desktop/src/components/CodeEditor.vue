<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { Compartment, EditorState, Prec, StateEffect, StateField, type Extension, type Text } from "@codemirror/state";
import {
  Decoration,
  EditorView,
  crosshairCursor,
  drawSelection,
  dropCursor,
  highlightActiveLine,
  highlightActiveLineGutter,
  highlightSpecialChars,
  keymap,
  lineNumbers,
  rectangularSelection,
  showTooltip,
  type Tooltip,
} from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { bracketMatching, indentOnInput, indentUnit } from "@codemirror/language";
import {
  autocompletion,
  closeBracketsKeymap,
  completionKeymap,
  startCompletion,
} from "@codemirror/autocomplete";
import { codeFolding, foldGutter, foldKeymap, foldService } from "@codemirror/language";
import { gotoLine, highlightSelectionMatches, openSearchPanel, searchKeymap } from "@codemirror/search";
import { toggleComment } from "@codemirror/commands";
import {
  editorTheme,
  latexAutoClose,
  latexCompletions,
  latexLanguage,
  overleafKeymap,
  reliableDragSelection,
  tabAcceptsCompletion,
  wrapSelection,
} from "../lib/editor";
import { checkedChanges, openSession, startSession, useProject } from "../lib/editorSessions";
import { foldRanges } from "../lib/folding";
import { commentButton, revealMark, reviewMarks, showMarks } from "../lib/reviewMarks";
import { drafts, marked, passagesIn, review, select, startComment } from "../lib/reviews";
import type { Suggestion } from "../lib/ai";
import { placeSuggestion } from "../lib/grammar";
import { acceptSuggestion, dismissSuggestion } from "../lib/grammarActions";
import { insertTemplate } from "../lib/snippets";
import { isOpen, openTool } from "../lib/desk";
import { FONT_FAMILIES, LINE_HEIGHTS, effectiveEditorTheme, isDarkUi, settings } from "../lib/settings";
import { lineColumn, parseReferences } from "../lib/references";
import {
  compile, editorBridge, gotoLocation, markContentDirty, notify, projectReferences, recentlyRan, save, session, state,
  type EditorCommand,
} from "../lib/store";

let cachedVisualExt: Extension | null = null;
let cachedVimExt: Extension | null = null;
let cachedEmacsExt: Extension | null = null;

async function loadVisualExt(): Promise<Extension> {
  if (!cachedVisualExt) {
    const mod = await import("../lib/visual");
    cachedVisualExt = mod.visual;
  }
  return cachedVisualExt;
}

async function loadKeybindingsExt(mode: typeof settings.keybindings): Promise<Extension> {
  if (mode === "vim") {
    if (!cachedVimExt) cachedVimExt = (await import("@replit/codemirror-vim")).vim();
    return cachedVimExt;
  }
  if (mode === "emacs") {
    if (!cachedEmacsExt) cachedEmacsExt = (await import("@replit/codemirror-emacs")).emacs();
    return cachedEmacsExt;
  }
  return [];
}

const host = ref<HTMLDivElement>();
let view: EditorView | null = null;

const layered = computed(() => state.ui.layers);
const formatted = computed(() => layered.value && state.ui.visual && state.openPath?.endsWith(".tex"));
const reviewing = computed(() => isOpen("review"));
/** Repeated clicks, or ⌥Enter, go through the marks that share a place. */
function openMarks(keys: string[]) {
  if (!keys.length) return false;
  select(keys[reviewing.value ? (keys.indexOf(review.selected) + 1) % keys.length : 0]);
  openTool("review", { quiet: true });
  return true;
}
function paintReview() {
  const any = marked.value.length || drafts.value.length;
  if (view) showMarks(view, any ? passagesIn(state.openPath, view.state.doc.toString()) : [], review.selected);
}

const refConf = new Compartment();
/** Underlines references without a label and labels defined more than once. */
function referencesExt(): Extension {
  const doc = view?.state.doc;
  const path = state.openPath;
  if (!doc || !path?.endsWith(".tex")) return [];
  const { labels, checkMissing } = projectReferences({ sync: false });
  const counts = new Map<string, number>();
  for (const { key } of labels) counts.set(key, (counts.get(key) ?? 0) + 1);
  const own = parseReferences(path, doc.toString());
  const mark = (from: number, to: number, name: string, title: string) =>
    Decoration.mark({ class: name, attributes: { title } }).range(from, to);
  const decorations = Decoration.set([
    ...own.uses.filter(use => checkMissing && !counts.has(use.key))
      .map(use => mark(use.from, use.to, "ref-missing", "No label matches this reference")),
    ...own.labels.filter(label => counts.get(label.key)! > 1)
      .map(label => mark(label.from, label.to, "label-duplicate", "This label is defined more than once")),
  ], true);
  return EditorView.decorations.compute(["doc"], state => state.doc === doc ? decorations : Decoration.none);
}

const grammarConf = new Compartment();
/** Underlines the passages that have a grammar suggestion and are still as they were checked. */
function grammarExt(): Extension {
  const doc = view?.state.doc;
  const path = state.openPath;
  const suggestions = state.grammar?.suggestions.filter(s => s.path === path);
  if (!doc || !suggestions?.length) return [];
  const text = doc.toString();
  const decorations = Decoration.set(suggestions.flatMap(s => {
    const from = placeSuggestion(text, s);
    if (from === null) return [];
    const attributes = { "data-grammar": String(s.id) };
    return [Decoration.mark({ class: "grammar-issue", attributes }).range(from, from + s.original.length)];
  }), true);
  return EditorView.decorations.compute(["doc"], state => state.doc === doc ? decorations : Decoration.none);
}

function issueTooltip(pos: number, issue: Suggestion): Tooltip {
  return {
    pos,
    above: true,
    create() {
      const dom = document.createElement("div");
      dom.className = "grammar-tooltip";
      // Set as text: the reason and the correction come from a model.
      const line = (text: string) => { dom.appendChild(document.createElement("p")).textContent = text; };
      line(issue.reason);
      line(`${issue.original} → ${issue.replacement || "(remove)"}`);
      const button = (label: string, run: () => void) => {
        const el = dom.appendChild(document.createElement("button"));
        el.type = "button";
        el.textContent = label;
        el.onmousedown = e => e.preventDefault();
        el.onclick = run;
      };
      button("Accept", () => void acceptSuggestion(issue));
      button("Dismiss", () => dismissSuggestion(issue.id));
      return { dom };
    },
  };
}

const showIssue = StateEffect.define<Tooltip | null>();
const issueField = StateField.define<Tooltip | null>({
  create: () => null,
  update(tooltip, tr) {
    if (tr.docChanged || tr.selection) tooltip = null;
    for (const effect of tr.effects) if (effect.is(showIssue)) tooltip = effect.value;
    return tooltip;
  },
  provide: field => showTooltip.from(field),
});

function openIssue(event: MouseEvent) {
  const marked = event.composedPath().find((el): el is HTMLElement => el instanceof HTMLElement && !!el.dataset.grammar);
  const issue = state.grammar?.suggestions.find(s => String(s.id) === marked?.dataset.grammar);
  const pos = view?.posAtCoords({ x: event.clientX, y: event.clientY });
  if (!view || !issue || pos == null) return false;
  view.dispatch({ effects: showIssue.of(issueTooltip(pos, issue)) });
  return true;
}

/** ⌘-click (Ctrl-click off macOS) on a reference goes to its label. */
function followReference(event: MouseEvent, view: EditorView) {
  const modifier = navigator.platform.startsWith("Mac") ? event.metaKey : event.ctrlKey;
  const path = state.openPath;
  if (!modifier || event.button !== 0 || !path?.endsWith(".tex")) return false;
  const pos = view.posAtCoords({ x: event.clientX, y: event.clientY });
  if (pos === null) return false;
  const use = parseReferences(path, view.state.doc.toString()).uses.find(u => u.from <= pos && pos <= u.to);
  if (!use) return false;
  event.preventDefault();
  const found = projectReferences().labels.filter(label => label.key === use.key);
  if (!found.length) notify("No label matches this reference");
  else {
    if (found.length > 1) notify("This label is defined more than once: showing the first");
    const { line, column } = lineColumn(state.texts[found[0].path], found[0].from);
    void gotoLocation(found[0].path, line, column);
  }
  return true;
}

const foldCache = new WeakMap<Text, ReturnType<typeof foldRanges>>();
const latexFolding = foldService.of(({ doc }, lineStart) => {
  let ranges = foldCache.get(doc);
  if (!ranges) foldCache.set(doc, (ranges = foldRanges(doc.toString())));
  return ranges.get(lineStart) ?? null;
});

const layoutConf = new Compartment();
function layoutExt(): Extension {
  const mode = formatted.value ? (cachedVisualExt ?? []) : [lineNumbers(), foldGutter()];
  // The last line scrolls clear of the fades at the top and bottom of the page.
  const edges = layered.value ? EditorView.scrollMargins.of(() => ({ top: 20, bottom: 44 })) : [];
  return [mode, edges, state.info?.overleafName ? commentButton(startComment) : []];
}

async function syncLayoutExt() {
  if (formatted.value && !cachedVisualExt) {
    await loadVisualExt();
    if (!view || !formatted.value) return;
  }
  reconfigure(layoutConf, layoutExt);
}

const themeConf = new Compartment();
const keybindingsConf = new Compartment();
const wrapConf = new Compartment();
const completeConf = new Compartment();
const bracketsConf = new Compartment();
const activeLineConf = new Compartment();
const spellConf = new Compartment();

function themeExt(): Extension {
  return editorTheme(
    layered.value ? (isDarkUi() ? "forest" : "manuscript") : effectiveEditorTheme(),
    settings.fontSize + (formatted.value ? 4 : layered.value ? 2 : 0),
    formatted.value ? "Inter, -apple-system, sans-serif" : FONT_FAMILIES[settings.fontFamily].css,
    LINE_HEIGHTS[settings.lineHeight].value,
  );
}
const keybindingsExt = (): Extension =>
  settings.keybindings === "vim" ? (cachedVimExt ?? []) : settings.keybindings === "emacs" ? (cachedEmacsExt ?? []) : [];

async function syncKeybindingsExt() {
  const mode = settings.keybindings;
  if (mode !== "default") {
    await loadKeybindingsExt(mode);
    if (!view || settings.keybindings !== mode) return;
  }
  reconfigure(keybindingsConf, keybindingsExt);
}
const wrapExt = (): Extension => (settings.lineWrapping ? EditorView.lineWrapping : []);
const completeExt = (): Extension =>
  settings.autoComplete ? autocompletion({ override: [latexCompletions], icons: false }) : [];
const bracketsExt = (): Extension => (settings.autoCloseBrackets ? latexAutoClose() : []);
const spellExt = (): Extension =>
  EditorView.contentAttributes.of({ spellcheck: settings.spellCheck ? "true" : "false", autocorrect: "off", autocapitalize: "off" });
const activeLineExt = (): Extension => (settings.highlightActiveLine ? [highlightActiveLine(), highlightActiveLineGutter()] : []);

// Briefly highlights the line we jumped to (SyncTeX, log entries, outline).
const flashEffect = StateEffect.define<number | null>();
const flashField = StateField.define({
  create: () => Decoration.none,
  update(deco, tr) {
    deco = deco.map(tr.changes);
    for (const e of tr.effects) {
      if (e.is(flashEffect)) {
        deco = e.value === null ? Decoration.none : Decoration.set([Decoration.line({ class: "cm-texcraft-flash" }).range(e.value)]);
      }
    }
    return deco;
  },
  provide: (f) => EditorView.decorations.from(f),
});

const staticExtensions: Extension[] = [
  Prec.high(keymap.of(overleafKeymap({ compile: () => void compile(), save: () => void save() }))),
  tabAcceptsCompletion,
  reliableDragSelection(),
  highlightSpecialChars(),
  drawSelection(),
  dropCursor(),
  EditorState.allowMultipleSelections.of(true),
  indentOnInput(),
  indentUnit.of("    "),
  bracketMatching(),
  rectangularSelection(),
  crosshairCursor(),
  highlightSelectionMatches(),
  latexLanguage,
  latexFolding,
  codeFolding(),
  flashField,
  issueField,
  keymap.of([...closeBracketsKeymap, ...defaultKeymap, ...searchKeymap, ...historyKeymap, ...foldKeymap, ...completionKeymap, indentWithTab]),
];

function extensions(): Extension[] {
  return [
    // Vim/Emacs must win over the default keymaps.
    Prec.highest(keybindingsConf.of(keybindingsExt())),
    ...staticExtensions,
    layoutConf.of(layoutExt()),
    refConf.of([]),
    grammarConf.of([]),
    Prec.highest(EditorView.domEventHandlers({ mousedown: followReference })),
    EditorView.domEventHandlers({
      click(event) {
        if (!view?.state.selection.main.empty) return false;
        return openIssue(event);
      },
    }),
    reviewMarks(openMarks),
    history(),
    activeLineConf.of(activeLineExt()),
    bracketsConf.of(bracketsExt()),
    completeConf.of(completeExt()),
    wrapConf.of(wrapExt()),
    themeConf.of(themeExt()),
    spellConf.of(spellExt()),
    EditorView.updateListener.of((u) => {
      if (u.docChanged) markContentDirty();
      if (u.selectionSet || u.docChanged) noteSelection(u.state);
      if (u.selectionSet || u.docChanged) {
        const head = u.state.selection.main.head;
        const line = u.state.doc.lineAt(head);
        const col = head - line.from + 1;
        if (state.cursor.line !== line.number) state.cursor.line = line.number;
        if (state.cursor.col !== col) state.cursor.col = col;
      }
    }),
  ];
}

function noteSelection({ selection, doc }: EditorState) {
  const { from, to } = selection.main;
  review.passage = selection.ranges.length === 1 && !!doc.sliceString(from, to).trim();
}

function setContent(text: string, path: string) {
  if (!view) return;
  useProject(session.generation);
  clearTimeout(flashTimer);
  view.dispatch({ effects: flashEffect.of(null) });
  // Each file keeps its own undo history and folds, like switching docs in Overleaf.
  const next = openSession(path, text, { state: view.state, scroll: view.scrollSnapshot() }, extensions());
  view.setState(next.state);
  if (next.scroll) view.dispatch({ effects: next.scroll });
  noteSelection(view.state);
  const head = view.state.selection.main.head;
  const line = view.state.doc.lineAt(head);
  state.cursor.line = line.number;
  state.cursor.col = head - line.from + 1;
  // A resumed state still holds what its compartments had when it was put away.
  for (const [conf, ext] of [
    [keybindingsConf, keybindingsExt], [layoutConf, layoutExt], [themeConf, themeExt], [wrapConf, wrapExt],
    [completeConf, completeExt], [bracketsConf, bracketsExt], [activeLineConf, activeLineExt], [spellConf, spellExt],
  ] as const) {
    reconfigure(conf, ext);
  }
  paintReview();
  reconfigure(refConf, referencesExt);
  reconfigure(grammarConf, grammarExt);
  if (formatted.value && !cachedVisualExt) void syncLayoutExt();
  if (settings.keybindings !== "default") void syncKeybindingsExt();
}

let flashTimer: ReturnType<typeof setTimeout> | undefined;
function goto(lineNumber: number, column = 1, length = 0) {
  if (!view) return;
  const doc = view.state.doc;
  const line = doc.line(Math.min(Math.max(1, lineNumber), doc.lines));
  const pos = Math.min(line.from + Math.max(0, column - 1), line.to);
  view.dispatch({
    selection: { anchor: pos, head: Math.min(pos + length, doc.length) },
    effects: [EditorView.scrollIntoView(pos, { y: "center" }), flashEffect.of(line.from)],
  });
  clearTimeout(flashTimer);
  flashTimer = setTimeout(() => view?.dispatch({ effects: flashEffect.of(null) }), 1500);
}

function runCommand(cmd: EditorCommand) {
  if (!view) return;
  view.focus();
  switch (cmd) {
    case "find":
      openSearchPanel(view);
      break;
    case "replace":
      openSearchPanel(view);
      requestAnimationFrame(() => view?.dom.querySelector<HTMLInputElement>(".cm-search input[name=replace]")?.focus());
      break;
    case "gotoLine":
      gotoLine(view);
      break;
    case "comment":
      if (!recentlyRan("comment")) toggleComment(view);
      break;
    case "bold":
      if (!recentlyRan("bold")) wrapSelection("\\textbf{", "}")(view);
      break;
    case "italic":
      if (!recentlyRan("italic")) wrapSelection("\\textit{", "}")(view);
      break;
  }
}

function insertSnippet(template: string, complete = false) {
  if (!view) return;
  insertTemplate(view, template);
  view.focus();
  if (complete) requestAnimationFrame(() => view && startCompletion(view));
}

onMounted(() => {
  useProject(session.generation);
  startSession(state.openKind === "text" ? state.openPath : null);
  view = new EditorView({
    parent: host.value!,
    state: EditorState.create({ doc: state.content, extensions: extensions() }),
  });
  paintReview();
  reconfigure(refConf, referencesExt);
  reconfigure(grammarConf, grammarExt);
  if (formatted.value && !cachedVisualExt) void syncLayoutExt();
  if (settings.keybindings !== "default") void syncKeybindingsExt();
  editorBridge.selection = () => {
    if (!view || view.state.selection.ranges.length !== 1) return null;
    const { from, to } = view.state.selection.main;
    return { position: from, text: view.state.sliceDoc(from, to) };
  };
  editorBridge.getContent = () => view?.state.doc.toString() ?? null;
  editorBridge.setContent = setContent;
  editorBridge.applyChanges = (changes) => {
    const spec = view && checkedChanges(view.state, changes);
    if (spec) view!.dispatch(spec);
    return !!spec;
  };
  editorBridge.goto = goto;
  editorBridge.revealReview = () => view && revealMark(view);
  editorBridge.focus = () => view?.focus();
  editorBridge.command = runCommand;
  editorBridge.insert = insertSnippet;
  editorBridge.replaceSelection = text => {
    if (!view) return;
    view.dispatch({ ...view.state.replaceSelection(text), scrollIntoView: true, userEvent: "input.complete" });
  };
  view.focus();
});

onBeforeUnmount(() => {
  clearTimeout(flashTimer);
  editorBridge.getContent = editorBridge.setContent = editorBridge.goto = editorBridge.focus = undefined;
  editorBridge.applyChanges = editorBridge.revealReview = undefined;
  editorBridge.selection = editorBridge.command = editorBridge.insert = editorBridge.replaceSelection = undefined;
  view?.destroy();
  view = null;
});

function reconfigure(conf: Compartment, ext: () => Extension) {
  view?.dispatch({ effects: conf.reconfigure(ext()) });
}
watch(
  () => [layered.value, formatted.value, settings.editorTheme, settings.fontSize, settings.fontFamily, settings.lineHeight, settings.overallTheme, isDarkUi()],
  () => reconfigure(themeConf, themeExt),
);
watch([marked, drafts, () => review.live, () => review.selected], paintReview);
watch(() => state.content, (_, __, cleanup) => {
  const timer = setTimeout(paintReview, 180);
  cleanup(() => clearTimeout(timer));
});
watch(
  [() => state.openPath, () => state.content, () => Object.values(state.texts), () => state.indexed, () => state.mainDocument],
  (_, __, cleanup) => {
    const timer = setTimeout(() => reconfigure(refConf, referencesExt), 300);
    cleanup(() => clearTimeout(timer));
  },
);
watch(() => state.grammar?.suggestions, () => {
  view?.dispatch({ effects: showIssue.of(null) });
  reconfigure(grammarConf, grammarExt);
});
watch(() => state.content, (_, __, cleanup) => {
  if (!state.grammar?.suggestions.some(s => s.path === state.openPath)) return;
  const timer = setTimeout(() => reconfigure(grammarConf, grammarExt), 180);
  cleanup(() => clearTimeout(timer));
});
watch([formatted, layered, () => state.info?.overleafName], () => void syncLayoutExt());
watch(() => settings.keybindings, () => void syncKeybindingsExt());
watch(() => settings.lineWrapping, () => reconfigure(wrapConf, wrapExt));
watch(() => settings.autoComplete, () => reconfigure(completeConf, completeExt));
watch(() => settings.autoCloseBrackets, () => reconfigure(bracketsConf, bracketsExt));
watch(() => settings.highlightActiveLine, () => reconfigure(activeLineConf, activeLineExt));
watch(() => settings.spellCheck, () => reconfigure(spellConf, spellExt));
</script>

<template>
  <div ref="host" :class="{ layered, formatted, reviewing }" class="h-full min-h-0 overflow-hidden" />
</template>

<style scoped>
:deep(.cm-editor) {
  height: 100%;
}
:deep(.grammar-issue) { cursor:pointer; text-decoration:underline dashed #7b61c9; text-underline-offset:5px; }
:deep(.grammar-tooltip) { max-width:20rem; padding:8px 10px; font:13px/1.5 Inter, -apple-system, sans-serif; }
:deep(.grammar-tooltip button) { margin:6px 8px 0 0; font-weight:600; text-decoration:underline; }
:deep(.ref-missing), :deep(.label-duplicate) {
  text-decoration: underline wavy var(--ol-red);
}
:deep(.cm-editor.cm-focused) {
  outline: none;
}
:deep(.cm-vim-panel),
:deep(.cm-vim-panel input) {
  font-family: Menlo, monospace;
  font-size: 13px;
}
.layered :deep(.cm-tooltip), .layered :deep(.cm-panels) {
  background:var(--popover);
  color:var(--ink);
  border:1px solid var(--popover-edge);
  box-shadow:var(--popover-shadow);
  border-radius:14px;
  padding:5px;
}
.layered :deep(.cm-tooltip-autocomplete > ul > li) { padding:5px 9px; border-radius:9px; }
.layered :deep(.cm-panels .cm-button), .layered :deep(.cm-panels .cm-textfield) {
  background:var(--sidebar-hover);
  color:inherit;
  border:none;
  border-radius:8px;
  padding:4px 8px;
  max-width:100%;
  text-transform:none;
}
.layered :deep(.cm-panels .cm-button:hover) { background:var(--sidebar-selected); }
.layered :deep(.cm-search) { font:13px/1.8 Inter, sans-serif; }
.layered :deep(.cm-search label) { white-space:nowrap; }
/* The last visible line fades into the page instead of being cut in half. */
.layered :deep(.cm-editor)::after {
  content:""; position:absolute; z-index:2; inset:auto 0 0; height:40px; pointer-events:none;
  background:linear-gradient(transparent, var(--app-bg));
}
.layered :deep(.cm-content) { padding:16px 20px 30vh 0; }
.layered :deep(.cm-gutters.cm-gutters-before) { border:none; padding-right:1px; }
/* The fold gutter takes its width out of the line number padding, so the text stays put. */
.layered :deep(.cm-lineNumbers .cm-gutterElement) { font-size:11px; min-width:24px; padding-right:5px; }
.layered :deep(.cm-foldGutter) { width:12px; }
.layered :deep(.cm-foldGutter .cm-gutterElement) { padding:0; text-align:center; }
.formatted :deep(.cm-content) { padding-left:24px; letter-spacing:-.02em; }
.formatted :deep(.cm-line span) { color:inherit; }
.formatted :deep(.visual-title), .formatted :deep(.visual-chapter), .formatted :deep(.visual-section) {
  font-size:1.9em; font-weight:650; letter-spacing:-.05em;
}
.formatted :deep(.visual-subsection), .formatted :deep(.visual-subsubsection) { font-weight:600; font-size:1.35em; }
.formatted :deep(.visual-textbf) { font-weight:700; }
.formatted :deep(.visual-emph), .formatted :deep(.visual-textit) { font-style:italic; }
.formatted :deep(.visual-label) { font-size:.68em; margin-left:.7em; opacity:.55; }
.formatted :deep(.figure-preview) { display:block; background:white; color:#172721; color-scheme:light; border-radius:10px; padding:8px; max-width:94%; max-height:290px; margin:12px auto; cursor:pointer; }
.formatted :deep(.visual-ref), .formatted :deep(.visual-cite) { text-decoration:underline dotted #82968a; }
.formatted :deep(.visual-cite)::before { content:"["; }
.formatted :deep(.visual-cite)::after { content:"]"; }
.formatted :deep(.formula) { cursor:pointer; letter-spacing:normal; }
.formatted :deep(.formula.display) { display:block; text-align:center; padding:.65em 0; }
</style>
