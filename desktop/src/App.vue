<script setup lang="ts">
import { defineAsyncComponent, watchEffect } from "vue";
import { state } from "./lib/store";
import EditorView from "./components/EditorView.vue";
import ProjectsView from "./components/ProjectsView.vue";
import Toasts from "./components/Toasts.vue";
import ConflictModal from "./components/ConflictModal.vue";

const WritingTools = defineAsyncComponent(() => import("./components/WritingTools.vue"));
const SettingsModal = defineAsyncComponent(() => import("./components/SettingsModal.vue"));
const ProjectSearch = defineAsyncComponent(() => import("./components/ProjectSearch.vue"));
const WordCountModal = defineAsyncComponent(() => import("./components/WordCountModal.vue"));
const ExportModal = defineAsyncComponent(() => import("./components/ExportModal.vue"));
const GrammarModal = defineAsyncComponent(() => import("./components/GrammarModal.vue"));
const VerifyModal = defineAsyncComponent(() => import("./components/VerifyModal.vue"));

// Mirror workspace palette state on <html> to avoid expensive `:root:has(...)` invalidations in WebKit.
watchEffect(() => {
  if (typeof document === "undefined") return;
  const desk = !state.info || (state.ui.layers && state.ui.layout !== "pdf");
  document.documentElement.classList.toggle("desk-palette", desk);
});
</script>

<template>
  <EditorView v-if="state.info" />
  <ProjectsView v-else />
  <!-- App-level so the menu bar can open them from the dashboard too. -->
  <SettingsModal v-if="state.ui.settingsOpen" />
  <WordCountModal v-if="state.ui.wordCountOpen && state.info && (!state.ui.layers || state.ui.layout === 'pdf')" />
  <WritingTools v-if="state.ui.writingTool && state.info" :tool="state.ui.writingTool" />
  <ProjectSearch v-if="state.ui.projectSearch && state.info" />
  <ExportModal v-if="state.ui.exportOpen && state.info" />
  <GrammarModal v-if="state.ui.grammarOpen && state.info" />
  <VerifyModal v-if="state.ui.verifyOpen && state.info" />
  <ConflictModal />
  <Toasts />
</template>
