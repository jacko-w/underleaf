<script setup lang="ts">
// Shown when the open file changed or was deleted on disk while it had unsaved edits
// (another editor, git, or an AI agent through MCP). Autosave waits for this choice.
import { computed } from "vue";
import { basename } from "../lib/latex";
import { resolveConflict, state } from "../lib/store";
import Btn from "./Btn.vue";
import Decision from "./Decision.vue";

const name = computed(() => basename(state.conflict?.path ?? ""));
const deleted = computed(() => state.conflict?.diskText === null);
</script>

<template>
  <Decision
    v-if="state.conflict"
    :title="deleted ? `${name} was deleted` : `${name} changed on disk`"
    :width="460"
    required
  >
    <p>
      <template v-if="deleted">
        The file was deleted outside Underleaf while you had unsaved changes. Keep your version to save it again, or
        discard your changes and close it.
      </template>
      <template v-else>
        The file was changed outside Underleaf (another editor, git, or an AI agent) while you had unsaved changes.
        Choose which version to keep; the other one is discarded.
      </template>
    </p>
    <template #actions>
      <Btn @click="resolveConflict('disk')">{{ deleted ? "Discard my changes" : "Load the version on disk" }}</Btn>
      <Btn variant="primary" @click="resolveConflict('mine')">Keep my version</Btn>
    </template>
  </Decision>
</template>
