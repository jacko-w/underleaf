<script setup lang="ts">
// A menu, or any small list, in the app's one popover. The trigger slot holds its button.
import { computed, onBeforeUnmount, ref, useId } from "vue";
import { closePopover, backPopover, openPopover, popover } from "../lib/overlay";

const props = withDefaults(defineProps<{
  width?: number;
  label?: string;
  /** What the menu opens beside, if not its button. */
  anchor?: () => Element | null | undefined;
}>(), { width: 240, label: "Menu" });
const slots = defineSlots<{ default(): unknown; trigger(props: { toggle: () => void; open: boolean }): unknown }>();

const id = useId();
const root = ref<HTMLElement>();
const step = computed(() => popover.value?.step?.id === id);
const open = computed(() => step.value || popover.value?.base.id === id);

function close(returnFocus = false) {
  if (step.value) backPopover();
  else if (open.value) closePopover(returnFocus);
}
function toggle() {
  if (open.value) return close(true);
  const anchor = props.anchor?.() ?? root.value!.querySelector("button")!;
  openPopover({ id, anchor, label: props.label, width: props.width, menu: true, body: () => slots.default() });
}
onBeforeUnmount(() => { if (open.value) closePopover(); });
defineExpose({ close });
</script>

<template>
  <div ref="root" class="dropdown">
    <slot name="trigger" :toggle="toggle" :open="open" />
  </div>
</template>
