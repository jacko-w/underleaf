<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from "vue";
import { showSource } from "../lib/desk";
import { useHost } from "../lib/host";
import { imagePreview, imageUrl } from "../lib/imagePreview";
import Btn from "./Btn.vue";
import Panel from "./Panel.vue";

const host = useHost();
const src = ref("");
const failed = ref(false);

function release() {
  if (src.value) URL.revokeObjectURL(src.value);
  src.value = "";
}

async function load() {
  const figure = imagePreview.value;
  release();
  failed.value = false;
  if (!figure) return;
  try {
    const url = await imageUrl(figure.path);
    if (imagePreview.value === figure) src.value = url;
    else URL.revokeObjectURL(url);
  } catch {
    if (imagePreview.value === figure) failed.value = true;
  }
}
watch(imagePreview, load, { immediate: true });

function edit() {
  const figure = imagePreview.value;
  if (host.kind === "dialog") host.close();
  showSource();
  figure?.edit?.();
}

onBeforeUnmount(release);
</script>

<template>
  <Panel title="Figure" width="84vw">
    <template v-if="imagePreview">
      <p class="name">{{ imagePreview.path }}</p>
      <p v-if="failed" role="alert">Couldn’t load this image.</p>
      <img v-else-if="src" :src="src" :alt="imagePreview.path" @error="failed = true" />
      <p v-else role="status">Loading image…</p>
    </template>
    <template v-if="imagePreview?.edit" #actions><Btn @click="edit">Edit source</Btn></template>
  </Panel>
</template>

<style scoped>
.name { margin:0 2px 10px; font-size:13px; color:var(--surface-muted); overflow-wrap:anywhere; }
/* Figures are drawn for paper, in either theme. */
img { display:block; width:100%; max-height:70vh; object-fit:contain; border-radius:15px; background:white; padding:12px; }
</style>
