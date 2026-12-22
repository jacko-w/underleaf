<script setup lang="ts">
// Floating tools leave the manuscript interactive. Only modal dialogs trap focus.
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { state } from "../lib/state";
import Icon from "./Icon.vue";

const props = withDefaults(defineProps<{ title: string; width?: string; layer?: boolean; requireChoice?: boolean; ownScroll?: boolean; back?: boolean }>(), { width: "32rem" });
const emit = defineEmits<{ close: []; back: [] }>();

const dialog = ref<HTMLElement>();
let resize: ResizeObserver | undefined;
let previousFocus: HTMLElement | null = null;
const floating = computed(() => props.layer && state.info && state.ui.layers && state.ui.layout !== "pdf");
const placement = ref({});

function place() {
  const el = dialog.value;
  if (!el || !floating.value) return;
  const trigger = previousFocus?.closest(".layer, .manuscript-row button") ?? document.querySelector(".manuscript-row button");
  const anchor = trigger?.getBoundingClientRect();
  const edge = 16;
  let x = anchor?.left ?? edge;
  let y = (anchor?.bottom ?? edge) + 10;
  if (anchor && trigger?.matches(".layer")) {
    x = anchor.left > innerWidth / 2 ? anchor.left - el.offsetWidth - 10 : anchor.right + 10;
    y = anchor.top;
  }
  placement.value = {
    left: Math.max(edge, Math.min(x, innerWidth - el.offsetWidth - edge)) + "px",
    top: Math.max(edge, Math.min(y, innerHeight - el.offsetHeight - edge)) + "px",
  };
}

function dismissLayer() {
  if (floating.value) emit("close");
}
const titleId = `modal-title-${Math.random().toString(36).slice(2, 9)}`;

const FOCUSABLE = "button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex='-1'])";

function onKey(e: KeyboardEvent) {
  if (dialog.value !== Array.from(document.querySelectorAll('[role="dialog"]')).at(-1)) return;
  if (e.key === "Escape") {
    if (props.requireChoice) return;
    if (e.defaultPrevented || document.querySelector('[role="menu"]') || (floating.value && e.shiftKey)) return;
    e.preventDefault();
    if (props.back) emit("back");
    else emit("close");
    return;
  }
  if (floating.value || e.key !== "Tab" || !dialog.value) return;
  const els = [...dialog.value.querySelectorAll<HTMLElement>(FOCUSABLE)];
  if (!els.length) return;
  const first = els[0];
  const last = els[els.length - 1];
  if (e.shiftKey && document.activeElement === first) {
    e.preventDefault();
    last.focus();
  } else if (!e.shiftKey && document.activeElement === last) {
    e.preventDefault();
    first.focus();
  }
}

onMounted(async () => {
  previousFocus = document.activeElement as HTMLElement | null;
  if (floating.value) {
    window.addEventListener("resize", place);
    window.addEventListener("clear-layers", dismissLayer);
  }
  document.addEventListener("keydown", onKey);
  await nextTick();
  place();
  if (floating.value && dialog.value) {
    resize = new ResizeObserver(place);
    resize.observe(dialog.value);
  }
  // An autofocus field inside (e.g. a name prompt) wins; otherwise focus the dialog itself.
  if (!dialog.value?.contains(document.activeElement)) dialog.value?.focus();
});
onBeforeUnmount(() => {
  resize?.disconnect();
  document.removeEventListener("keydown", onKey);
  window.removeEventListener("resize", place);
  window.removeEventListener("clear-layers", dismissLayer);
  if (!floating.value || dialog.value?.contains(document.activeElement)) previousFocus?.focus?.();
});
</script>

<template>
  <Teleport to="body">
    <div :class="floating ? 'contents' : 'fixed inset-0 z-[100] flex items-start justify-center bg-black/20 backdrop-blur-md pt-[10vh]'" @mousedown.self="!requireChoice && emit('close')">
      <div
        ref="dialog"
        class="flex max-h-[80vh] max-w-[calc(100vw-2rem)] flex-col overflow-hidden rounded-[22px] bg-surface text-surface-fg shadow-2xl outline-none"
        :class="{ 'tool-layer': floating }"
        :style="{ width: props.width, ...(floating ? placement : {}) }"
        role="dialog"
        :aria-modal="!floating"
        :aria-labelledby="titleId"
        tabindex="-1"
      >
        <header class="flex items-center justify-between px-5 pt-4 pb-2">
          <button v-if="back" class="mr-2 grid size-7 place-items-center rounded-full hover:bg-sidebar-hover" aria-label="Back" @click="emit('back')">
            <Icon name="chevron_left" />
          </button>
          <h2 :id="titleId" class="flex-1 text-[17px] font-semibold">{{ props.title }}</h2>
          <button v-if="!requireChoice" class="rounded p-1 text-surface-muted hover:bg-surface-hover" aria-label="Close" @click="emit('close')">
            <Icon name="close" />
          </button>
        </header>
        <div class="min-h-0 flex-1" :class="props.ownScroll ? 'flex flex-col' : 'overflow-auto'">
          <slot />
        </div>
        <footer v-if="$slots.footer" class="flex flex-wrap justify-end gap-2 px-5 py-3">
          <slot name="footer" />
        </footer>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.tool-layer {
  position:fixed; z-index:100; max-width:min(42rem, calc(100vw - 32px));
  max-height:min(36rem, calc(100vh - 96px)); border-radius:22px;
  box-shadow:0 8px 36px #102b231c, 0 0 0 1px #18382e20;
}
</style>
