<script setup lang="ts">
// A question the work stops for. It waits for its turn, makes everything behind it inert and
// gives the focus back. Put the button that changes nothing first and give it `autofocus`.
import { onBeforeUnmount, ref, useId, watch } from "vue";
import { joinQueue } from "../lib/overlay";

const props = withDefaults(defineProps<{
  title: string;
  width?: number;
  /** Has no way out but its buttons. */
  required?: boolean;
}>(), { width: 380 });
const emit = defineEmits<{ close: []; turn: [] }>();

const { turn, leave } = joinQueue();
const dialog = ref<HTMLDialogElement>();
const titleId = useId();
const dismiss = () => { if (!props.required) emit("close"); };

watch(dialog, el => {
  if (!el) return;
  el.showModal();
  emit("turn");
}, { flush: "post" });
onBeforeUnmount(() => {
  dialog.value?.close();
  leave();
});
</script>

<template>
  <Teleport to="body">
    <dialog v-if="turn" ref="dialog" class="decision" :style="{ width: width + 'px' }" :aria-labelledby="titleId"
      @cancel.prevent @keydown.esc.stop.prevent="dismiss" @click.self="dismiss">
      <div class="decision-body">
        <h2 :id="titleId">{{ title }}</h2>
        <slot />
        <div class="panel-actions"><slot name="actions" /></div>
      </div>
    </dialog>
  </Teleport>
</template>
