<script setup lang="ts">
import { onBeforeUnmount, onMounted, watchEffect } from "vue";
import { clearDesk, desk, leavePanel, onDesk } from "./lib/desk";
import { installEscape } from "./lib/overlay";
import { state } from "./lib/store";
import { followWindowControls } from "./lib/windowControls";
import ConflictModal from "./components/ConflictModal.vue";
import EditorView from "./components/EditorView.vue";
import LayerDesk from "./components/LayerDesk.vue";
import PopoverHost from "./components/PopoverHost.vue";
import ProjectsView from "./components/ProjectsView.vue";
import Questions from "./components/Questions.vue";
import Toasts from "./components/Toasts.vue";
import ToolHost from "./components/ToolHost.vue";

// Mirror workspace palette state on <html> to avoid expensive `:root:has(...)` invalidations in WebKit.
watchEffect(() => {
  if (typeof document !== "undefined") document.documentElement.classList.toggle("desk-palette", onDesk.value);
});

followWindowControls();
let offEscape = () => {};
onMounted(() => {
  offEscape = installEscape({
    clear: () => {
      if (onDesk.value) clearDesk();
      return onDesk.value;
    },
    leave: leavePanel,
  });
});
onBeforeUnmount(() => offEscape());
</script>

<template>
  <!-- Back to front: the page, its panels and shortcuts, one popover, one decision. -->
  <div class="relative h-full">
    <EditorView v-if="state.info" />
    <ProjectsView v-else />
    <LayerDesk v-if="onDesk" />
    <ToolHost v-else-if="desk.dialog" :id="desk.dialog" :key="state.info?.root" kind="dialog" />
    <PopoverHost />
    <ConflictModal />
    <Questions />
    <Toasts />
  </div>
</template>
