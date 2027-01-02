<script setup lang="ts">
// The root of every tool. The same content becomes a side panel, a popover, or in the Classic
// layout a dialog or a column:
//
//   <Panel title="Sync with Overleaf" :back="file?.name" @back="file = undefined" :reading="!!file">
//     <template #controls>  the first controls. On the left they share the window buttons' row,
//                           so there is no empty band above the content. </template>
//     …content, which scrolls…
//     <template #actions>   the buttons that finish it, after the content: at most one primary </template>
//     <template #pinned>    what stays at the bottom, such as a message field. Its last row sits
//                           beside the corner button. </template>
//   </Panel>
//
// The title shows in a popover and in Classic. A panel has none, because its circle names it.
// `back` names the nested step that is showing and draws the way out of it, which
// Escape takes too. `reading` asks for the wide measure while it is true.
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch, watchEffect } from "vue";
import { setBack, setReading } from "../lib/desk";
import { useHost } from "../lib/host";
import Icon from "./Icon.vue";
import Modal from "./Modal.vue";

defineOptions({ inheritAttrs: false });
const props = withDefaults(defineProps<{
  title: string;
  back?: string;
  reading?: boolean;
  /** Width of the Classic dialog. */
  width?: string;
}>(), { reading: undefined });
const emit = defineEmits<{ back: [] }>();
defineSlots<{ default?(): unknown; controls?(): unknown; actions?(): unknown; pinned?(): unknown }>();

const host = useHost();
const scroller = ref<HTMLElement>();
const backButton = ref<HTMLButtonElement>();
/** On the left the first row is fixed beside the window buttons. */
const bar = computed(() => host.kind === "panel" && host.side === "left");
defineExpose({ scroller });

watchEffect(onCleanup => {
  const id = host.id;
  if (!id || host.kind !== "panel") return;
  setReading(id, props.reading);
  onCleanup(() => setReading(id));
});
watchEffect(onCleanup => {
  if (host.id && host.kind === "panel" && props.back) onCleanup(setBack(host.id, () => emit("back")));
});

// Each step keeps its own scroll position, also while another tool has the side.
const step = computed(() => `${host.id}:${props.back ?? ""}`);
onMounted(() => { if (scroller.value) scroller.value.scrollTop = positions.get(step.value) ?? 0; });
onBeforeUnmount(() => keep(step.value));
watch(step, (_, previous) => keep(previous));
watch(step, async (now, previous) => {
  if (now.split(":")[0] !== previous.split(":")[0]) return;
  if (scroller.value) scroller.value.scrollTop = positions.get(now) ?? 0;
  await nextTick();
  // The control that was used is gone with its step.
  if (document.activeElement === document.body) (backButton.value ?? scroller.value)?.focus({ preventScroll: true });
}, { flush: "post" });
function keep(name: string) {
  if (host.kind === "panel" && scroller.value) positions.set(name, scroller.value.scrollTop);
}
</script>

<script lang="ts">
const positions = new Map<string, number>();
</script>

<template>
  <Modal v-if="host.kind === 'dialog'" :title="back ?? title" :width="width" :back="!!back" @back="emit('back')" @close="host.close()">
    <div class="px-5 pb-4 text-[13px]" v-bind="$attrs">
      <div v-if="$slots.controls" class="mb-3 flex items-center gap-2"><slot name="controls" /></div>
      <slot />
      <div v-if="$slots.pinned" class="sticky bottom-0 bg-surface pt-3"><slot name="pinned" /></div>
    </div>
    <template v-if="$slots.actions" #footer><slot name="actions" /></template>
  </Modal>

  <aside v-else-if="host.kind === 'column'" :aria-label="title" class="flex min-w-0 flex-col" v-bind="$attrs">
    <slot name="controls" />
    <div ref="scroller" class="min-h-0 flex-1 overflow-auto"><slot /></div>
    <slot name="pinned" />
  </aside>

  <div v-else class="panel-body" :class="host.kind === 'panel' && ['panel', host.side]">
    <!-- In the small popover the first controls take the title's place. -->
    <h2 v-if="host.kind === 'popover' && !$slots.controls" class="panel-title">{{ title }}</h2>
    <div v-if="bar" class="panel-bar" data-tauri-drag-region>
      <button v-if="back" ref="backButton" class="panel-back" @click="emit('back')"><Icon name="chevron_left" :size="19" /><span class="truncate">{{ back }}</span></button>
      <slot name="controls" />
    </div>
    <div ref="scroller" class="panel-scroll" :class="{ pinned: $slots.pinned }" tabindex="-1">
      <div v-if="!bar && (back || $slots.controls)" class="panel-first">
        <button v-if="back" ref="backButton" class="panel-back" @click="emit('back')"><Icon name="chevron_left" :size="19" /><span class="truncate">{{ back }}</span></button>
        <slot name="controls" />
      </div>
      <div v-bind="$attrs"><slot /></div>
      <div v-if="$slots.actions" class="panel-actions"><slot name="actions" /></div>
    </div>
    <div v-if="$slots.pinned" class="panel-pinned"><slot name="pinned" /></div>
  </div>
</template>
