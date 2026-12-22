<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { imagePreview, imageUrl } from "../lib/imagePreview";
import Icon from "./Icon.vue";

const figure = imagePreview.value!;
const dialog = ref<HTMLDialogElement>();
const src = ref("");
const failed = ref(false);

function close() {
  dialog.value?.close();
  imagePreview.value = null;
}

function edit() {
  close();
  figure.edit?.();
}

onMounted(async () => {
  dialog.value!.showModal();
  try {
    const url = await imageUrl(figure.path);
    if (imagePreview.value === figure) src.value = url;
    else URL.revokeObjectURL(url);
  } catch {
    failed.value = true;
  }
});

onBeforeUnmount(() => {
  if (src.value) URL.revokeObjectURL(src.value);
  if (imagePreview.value === figure) close();
});
</script>

<template>
  <dialog ref="dialog" aria-modal="true" aria-labelledby="figure-name" @cancel.prevent="close"
    @click.self="close" @keydown.stop>
    <figure>
      <header>
        <span id="figure-name">{{ figure.path }}</span>
        <button v-if="figure.edit" @click="edit">Edit source</button>
        <button aria-label="Close preview" autofocus @click="close"><Icon name="close" /></button>
      </header>
      <p v-if="failed">Couldn’t load this image.</p>
      <img v-else-if="src" :src="src" :alt="figure.path" @error="failed = true" />
      <p v-else>Loading image…</p>
    </figure>
  </dialog>
</template>

<style scoped>
dialog {
  color-scheme:light; margin:auto; padding:0; border:0; border-radius:22px;
  max-width:94vw; max-height:94vh; background:white; color:#172721;
  box-shadow:0 20px 70px #08171040;
}
dialog::backdrop {
  background:rgb(8 22 17 / 27%);
  -webkit-backdrop-filter:blur(14px);
  backdrop-filter:blur(14px);
}
figure { padding:14px 20px 20px; }
header { display:flex; align-items:center; gap:8px; margin-bottom:12px; font-size:13px; }
header span { flex:1; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
button { flex:none; border-radius:20px; padding:8px; }
button:hover { background:#13865415; }
img { width:min(84vw, 130vh); height:auto; max-height:calc(90vh - 90px); object-fit:contain; }
</style>
