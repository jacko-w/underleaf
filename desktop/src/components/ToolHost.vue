<script setup lang="ts">
// Renders a tool and tells it where it is.
import { provide, reactive, toRef } from "vue";
import { closeTool } from "../lib/desk";
import { hostKey, type Host } from "../lib/host";
import type { Side, Tool } from "../lib/layers";
import { toolViews } from "./toolViews";

const props = defineProps<{ id: Tool; kind: Host["kind"]; side?: Side }>();
provide(hostKey, reactive({
  id: toRef(props, "id"),
  kind: toRef(props, "kind"),
  side: toRef(() => props.side ?? null),
  close: () => closeTool(props.id),
}));
</script>

<template>
  <component :is="toolViews[id]" />
</template>
