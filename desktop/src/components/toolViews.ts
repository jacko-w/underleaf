// The component behind each tool. LayerDesk.vue puts it in a panel, PopoverHost.vue in the
// popover and App.vue in a Classic dialog.
import { defineAsyncComponent, type Component } from "vue";
import type { Tool } from "../lib/layers";
import PdfPane from "./PdfPane.vue";
import ResearchPanel from "./ResearchPanel.vue";
import ReviewPanel from "./ReviewPanel.vue";
import Sidebar from "./Sidebar.vue";
import WordCount from "./WordCount.vue";

const WritingTools = defineAsyncComponent(() => import("./WritingTools.vue"));

export const toolViews: Record<Tool, Component> = {
  files: Sidebar,
  review: ReviewPanel,
  sync: defineAsyncComponent(() => import("./SyncDialog.vue")),
  search: defineAsyncComponent(() => import("./ProjectSearch.vue")),
  settings: defineAsyncComponent(() => import("./SettingsModal.vue")),
  history: defineAsyncComponent(() => import("./VersionHistory.vue")),
  overleaf: defineAsyncComponent(() => import("./OverleafModal.vue")),
  pdf: PdfPane,
  grammar: defineAsyncComponent(() => import("./GrammarCheck.vue")),
  ask: ResearchPanel,
  incognito: defineAsyncComponent(() => import("./IncognitoDialog.vue")),
  figure: defineAsyncComponent(() => import("./ImagePreview.vue")),
  verify: defineAsyncComponent(() => import("./VerifyModal.vue")),
  export: defineAsyncComponent(() => import("./ExportModal.vue")),
  words: WordCount,
  symbols: WritingTools,
  equations: WritingTools,
  citations: WritingTools,
  figures: WritingTools,
  references: WritingTools,
  table: WritingTools,
};
