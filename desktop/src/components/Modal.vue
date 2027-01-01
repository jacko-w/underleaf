<script setup lang="ts">
// A dialog in the Classic layout. Tools reach it through Panel.vue.
import { nextTick, onBeforeUnmount, onMounted, ref, useId } from "vue";
import { onEscape } from "../lib/overlay";
import Icon from "./Icon.vue";

const props = withDefaults(defineProps<{ title: string; width?: string; back?: boolean }>(), { width: "32rem" });
const emit = defineEmits<{ close: []; back: [] }>();

const dialog = ref<HTMLElement>();
const titleId = useId();
let previousFocus: HTMLElement | null = null;
let offEscape = () => {};

const FOCUSABLE = "button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex='-1'])";

function keepFocus(event: KeyboardEvent) {
  const els = [...dialog.value!.querySelectorAll<HTMLElement>(FOCUSABLE)];
  if (!els.length) return;
  const [from, to] = event.shiftKey ? [els[0], els[els.length - 1]] : [els[els.length - 1], els[0]];
  if (document.activeElement !== from) return;
  event.preventDefault();
  to.focus();
}

onMounted(async () => {
  previousFocus = document.activeElement as HTMLElement | null;
  offEscape = onEscape(() => { if (props.back) emit("back"); else emit("close"); });
  await nextTick();
  // An autofocus field inside (e.g. a name prompt) wins; otherwise focus the dialog itself.
  if (!dialog.value?.contains(document.activeElement)) dialog.value?.focus();
});
onBeforeUnmount(() => {
  offEscape();
  previousFocus?.focus?.();
});
</script>

<template>
  <Teleport to="body">
    <div class="fixed inset-0 z-[100] flex items-start justify-center bg-black/20 pt-[10vh] backdrop-blur-md" @mousedown.self="emit('close')">
      <div
        ref="dialog"
        class="classic-dialog flex max-h-[80vh] max-w-[calc(100vw-2rem)] flex-col overflow-hidden rounded-[22px] bg-surface text-surface-fg shadow-2xl outline-none"
        :style="{ width: props.width }"
        role="dialog"
        aria-modal="true"
        :aria-labelledby="titleId"
        tabindex="-1"
        @keydown.tab="keepFocus"
      >
        <header class="flex items-center justify-between px-5 pt-4 pb-2">
          <button v-if="back" class="mr-2 grid size-7 place-items-center rounded-full hover:bg-sidebar-hover" aria-label="Back" @click="emit('back')">
            <Icon name="chevron_left" />
          </button>
          <h2 :id="titleId" class="flex-1 text-[17px] font-semibold">{{ props.title }}</h2>
          <button class="rounded p-1 text-surface-muted hover:bg-surface-hover" aria-label="Close" @click="emit('close')">
            <Icon name="close" />
          </button>
        </header>
        <div class="min-h-0 flex-1 overflow-auto">
          <slot />
        </div>
        <footer v-if="$slots.footer" class="flex flex-wrap justify-end gap-2 px-5 py-3">
          <slot name="footer" />
        </footer>
      </div>
    </div>
  </Teleport>
</template>
