// Native menu bar: dispatches `menu://action` events and mirrors UI state into check marks.
import { watch } from "vue";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { ipc, type Engine } from "./ipc";
import { FONT_SIZES, settings, type OverallTheme } from "./settings";
import {
  closeProject,
  compile,
  editorBridge,
  flushSave,
  notify,
  openProject,
  quit,
  recentlyRan,
  recompileFromScratch,
  save,
  state,
  syncToPdf,
  toggleOutline,
  panelInSidebar,
  type EditorCommand,
  type Layout,
} from "./store";
import { downloadPdf, revealProject, uploadFiles } from "./actions";
import { syncFromPdfView } from "./pdfSync";
import { writingTools, type WritingTool } from "./writing";

/** Insert menu: snippets with `#{}` fields (the selection fills the first one). */
const INSERTS: Record<string, { tpl: string; complete?: boolean }> = {
  section: { tpl: "\\section{#{}}\n" },
  subsection: { tpl: "\\subsection{#{}}\n" },
  subsubsection: { tpl: "\\subsubsection{#{}}\n" },
  itemize: { tpl: "\\begin{itemize}\n\t\\item #{}\n\\end{itemize}\n" },
  enumerate: { tpl: "\\begin{enumerate}\n\t\\item #{}\n\\end{enumerate}\n" },
  figure: {
    tpl: "\\begin{figure}[h]\n\t\\centering\n\t\\includegraphics[width=0.8\\linewidth]{#{}}\n\t\\caption{#{Caption}}\n\t\\label{fig:#{label}}\n\\end{figure}\n",
  },
  table: {
    tpl: "\\begin{table}[h]\n\t\\centering\n\t\\begin{tabular}{#{c c c}}\n\t\t#{} &  &  \\\\\n\t\\end{tabular}\n\t\\caption{#{Caption}}\n\t\\label{tab:#{label}}\n\\end{table}\n",
  },
  equation: { tpl: "\\begin{equation}\n\t#{}\n\\end{equation}\n" },
  align: { tpl: "\\begin{align}\n\t#{} &= #{} \\\\\n\\end{align}\n" },
  cite: { tpl: "\\cite{#{}}", complete: true },
  ref: { tpl: "\\ref{#{}}", complete: true },
  label: { tpl: "\\label{#{}}" },
  footnote: { tpl: "\\footnote{#{}}" },
  link: { tpl: "\\href{#{https://}}{#{}}" },
};

const EDITOR_COMMANDS: Record<string, EditorCommand> = {
  "edit.find": "find",
  "edit.replace": "replace",
  "edit.goto_line": "gotoLine",
  "edit.comment": "comment",
  "edit.bold": "bold",
  "edit.italic": "italic",
};

function openSettings(tab: typeof state.ui.settingsTab = "index") {
  state.ui.settingsTab = tab;
  state.ui.settingsOpen = true;
}

async function openFolder() {
  const dir = await openDialog({ directory: true, title: "Open LaTeX project folder" });
  if (typeof dir === "string") await openProject(dir);
}

function setFontSize(size: number) {
  settings.fontSize = Math.min(FONT_SIZES.at(-1)!, Math.max(FONT_SIZES[0], size));
}

async function handle(id: string) {
  if (id === "edit.find" && (document.activeElement?.closest(".pdf-pane") || state.ui.layout === "pdf")) {
    state.ui.pdfFind = true;
    document.querySelector<HTMLInputElement>("[data-pdf-find]")?.select();
    return;
  }
  // Editor shortcuts may reach both CodeMirror and the menu; the editor bridge dedupes those.
  if (EDITOR_COMMANDS[id]) return editorBridge.command?.(EDITOR_COMMANDS[id]);
  if (id.startsWith("insert.")) {
    const tool = id.slice("insert.".length);
    if (tool in writingTools) {
      if (state.openKind === "text" && editorBridge.selection?.()) state.ui.writingTool = tool as WritingTool;
      return;
    }
    const ins = INSERTS[tool];
    if (ins && state.openKind === "text") editorBridge.insert?.(ins.tpl, ins.complete);
    return;
  }
  if (id.startsWith("engine:")) {
    state.engine = id.slice("engine:".length) as Engine;
    return;
  }
  if (id.startsWith("layout:")) {
    state.ui.layout = id.slice("layout:".length) as Layout;
    return;
  }
  if (id.startsWith("theme:")) {
    settings.overallTheme = id.slice("theme:".length) as OverallTheme;
    return;
  }

  switch (id) {
    case "edit.find_project":
      if (state.info) state.ui.projectSearch = true;
      return;
    case "app.settings":
      return openSettings();
    case "app.quit":
      return quit();
    case "file.new_project":
      if (state.info && !(await closeProject())) return;
      state.ui.newProjectRequested = true;
      return;
    case "file.open":
      return openFolder();
    case "file.projects":
    case "file.close_project":
      await closeProject();
      return;
    case "file.new_file":
    case "file.new_folder":
      if (!state.ui.layers) state.ui.showReview = state.ui.researchOpen = false;
      state.ui.sidebarCollapsed = false;
      state.ui.fileModal = id === "file.new_file" ? "file" : "folder";
      return;
    case "file.upload":
      return uploadFiles();
    case "file.save":
      // ⌘S saves and recompiles, as in Overleaf.
      if (recentlyRan("save")) return;
      await save();
      return compile();
    case "file.sync":
      if (state.info?.overleafName && !document.querySelector('[role="dialog"]')) state.ui.syncOpen = true;
      return;
    case "file.incognito":
      if (state.info?.overleafName && !document.querySelector('[role="dialog"]')) state.ui.incognitoOpen = true;
      return;
    case "file.download_pdf":
      return downloadPdf();
    case "file.export_markdown":
      if (state.info && !document.querySelector('[role="dialog"]')) state.ui.exportOpen = true;
      return;
    case "file.reveal":
      return revealProject();
    case "view.file_tree":
      state.ui.sidebarCollapsed = (state.ui.layers || !panelInSidebar()) && !state.ui.sidebarCollapsed;
      if (!state.ui.layers) state.ui.showReview = state.ui.researchOpen = false;
      return;
    case "view.outline":
      toggleOutline();
      return;
    case "view.logs":
      state.ui.showLogs = !state.ui.showLogs;
      if (state.ui.showLogs && state.ui.layout === "editor") state.ui.layout = "split";
      return;
    case "view.font_bigger":
      return setFontSize(settings.fontSize + 1);
    case "view.font_smaller":
      return setFontSize(settings.fontSize - 1);
    case "view.font_reset":
      return setFontSize(14);
    case "build.compile":
      return compile();
    case "build.compile_scratch":
      await flushSave();
      return recompileFromScratch();
    case "build.auto_compile":
      state.autoCompile = !state.autoCompile;
      return;
    case "build.draft":
      state.draft = !state.draft;
      return;
    case "build.stop_on_error":
      state.stopOnFirstError = !state.stopOnFirstError;
      return;
    case "build.sync_to_pdf":
      return syncToPdf();
    case "build.sync_to_code":
      return syncFromPdfView();
    case "build.set_main":
      if (state.openPath?.endsWith(".tex")) {
        state.mainDocument = state.openPath;
        notify(`${state.openPath} is now the main document`, "success");
      } else notify("Open a .tex file to make it the main document");
      return;
    case "build.grammar":
      if (state.info && !document.querySelector('[role="dialog"]')) state.ui.grammarOpen = true;
      return;
    case "build.verify":
      if (state.info && !document.querySelector('[role="dialog"]')) state.ui.verifyOpen = true;
      return;
    case "build.word_count":
      state.ui.wordCountOpen = true;
      return;
    case "build.clear_cache":
      await ipc.clearBuildDir().catch(() => undefined);
      notify("Cached build files cleared", "success");
      return;
    case "help.shortcuts":
      return openSettings("shortcuts");
    case "help.mcp":
      return openSettings("agent");
    case "help.latex_guide":
      return invoke("open_external", { url: "https://en.wikibooks.org/wiki/LaTeX" });
    case "help.ctan":
      return invoke("open_external", { url: "https://ctan.org/search" });
  }
}

export async function installMenuBar() {
  await listen<string>("menu://action", (e) => {
    void handle(e.payload).catch((err) => notify(String(err), "error"));
  });

  // Keep check marks and enabled items in sync with the UI.
  let lastMenuJson = "";
  watch(
    () => ({
      projectOpen: !!state.info,
      linked: !!state.info?.overleafName,
      hasPdf: !!state.pdfData,
      autoCompile: state.autoCompile,
      draft: state.draft,
      stopOnFirstError: state.stopOnFirstError,
      engine: state.engine,
      installedEngines: state.engines.filter((e) => e.installed).map((e) => e.engine),
      layout: state.ui.layout,
      theme: settings.overallTheme,
      showFileTree: (state.ui.layers || !panelInSidebar()) && !state.ui.sidebarCollapsed,
      showOutline: (state.ui.layers || !panelInSidebar()) && state.ui.showOutline,
      showLogs: state.ui.showLogs,
    }),
    (sync) => {
      const json = JSON.stringify(sync);
      if (json === lastMenuJson) return;
      lastMenuJson = json;
      void invoke("update_menu_state", { sync }).catch(() => undefined);
    },
    { immediate: true, deep: true },
  );
}
