<script setup lang="ts">
// The one popover. What it shows, and the way back from a step, is in lib/overlay.ts.
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch, watchPostEffect } from "vue";
import { desk, frame, onDesk } from "../lib/desk";
import {
  anchorTarget, backPopover, closePopover, currentPopover, placePopover, popover, popoverElement, type Anchor, type Box, type Popover,
} from "../lib/overlay";
import { state } from "../lib/state";
import Icon from "./Icon.vue";
import ToolHost from "./ToolHost.vue";

const element = ref<HTMLElement>();
const position = ref<Record<string, string>>({});
watchPostEffect(() => { popoverElement.value = element.value ?? null; });

const base = computed(() => popover.value?.base);
const step = computed(() => popover.value?.step);

/** The space it may use: its own panel, the page, or the window. */
function areaFor(target: Element | Box): Box {
  const panel = "closest" in target ? target.closest(".layer")?.getBoundingClientRect() : undefined;
  if (panel) return { left: panel.left + 8, right: panel.right - 8, top: panel.top + 48, bottom: panel.bottom - 86 };
  const bottom = desk.height - 10;
  if (!onDesk.value || !state.info) return { left: 8, right: desk.width - 8, top: 8, bottom };
  return { left: frame.value.start + 4, right: frame.value.start + frame.value.span - 4, top: 10, bottom };
}

function boxOf(anchor: Anchor) {
  const target = anchorTarget(anchor);
  if (!target) return;
  if (!("getBoundingClientRect" in target)) return { target, box: target };
  const box = target.getBoundingClientRect();
  if (!target.isConnected || !box.width || box.bottom < 0 || box.top > desk.height) return;
  return { target, box };
}

// The desk, the text and the panels all move, so it follows its anchor while it is open.
let following = 0;
function follow() {
  cancelAnimationFrame(following);
  const el = element.value;
  if (!el || !base.value) return;
  const found = boxOf(base.value.anchor);
  if (!found) return closePopover();
  const area = areaFor(found.target);
  const width = Math.min(currentPopover.value!.width, area.right - area.left);
  const shortcut = "matches" in found.target && found.target.matches(".point");
  const height = Math.min(el.scrollHeight + 2, area.bottom - area.top);
  const at = placePopover(found.box, { width, height }, area, shortcut);
  const next = {
    left: at.left + "px", top: at.top + "px", width: width + "px", maxHeight: area.bottom - area.top + "px",
  };
  if (Object.entries(next).some(([key, value]) => position.value[key] !== value)) position.value = next;
  following = requestAnimationFrame(follow);
}

const items = () => [...element.value?.querySelectorAll<HTMLElement>("[role^=menuitem]:not(:disabled)") ?? []]
  .filter(item => item.offsetParent);

watch(currentPopover, async (now, before) => {
  document.documentElement.classList.toggle("popover-open", !!now);
  if (!now) return;
  await nextTick();
  follow();
  if (now.quiet || (before && !step.value && base.value === now)) return;
  const first = now.menu && (items().find(item => item.getAttribute("aria-checked") === "true") ?? items()[0]);
  const field = element.value?.querySelector<HTMLElement>("[autofocus]");
  (first || field || element.value)?.focus({ preventScroll: true });
}, { flush: "post" });

// A chosen item acts first. If it opened nothing of its own, its menu then closes, and the focus
// goes back unless the item moved it.
let clicked: Popover | undefined;
function choose(event: MouseEvent) {
  const item = (event.target as HTMLElement).closest("[role^=menuitem]");
  if (!clicked?.menu || clicked !== currentPopover.value || !item || item.matches(":disabled")) return;
  if (step.value) backPopover();
  else closePopover(!!element.value?.contains(document.activeElement));
}

function outside(event: PointerEvent) {
  const target = event.target as Node;
  if (!popover.value || element.value?.contains(target)) return;
  const anchor = anchorTarget(popover.value.base.anchor);
  if (!(anchor instanceof Node && anchor.contains(target))) closePopover();
}

function keys(event: KeyboardEvent) {
  const menu = currentPopover.value?.menu;
  if (event.key === "Tab") {
    const stops = [...element.value!.querySelectorAll<HTMLElement>("button:enabled, input:enabled, select:enabled, textarea:enabled, summary, [href]")]
      .filter(el => el.offsetParent && el.tabIndex >= 0);
    if (menu || !stops.length || document.activeElement === (event.shiftKey ? stops[0] : stops.at(-1))) {
      event.preventDefault();
      closePopover(true);
    }
    return;
  }
  if (!menu) return;
  const list = items();
  const index = list.indexOf(document.activeElement as HTMLElement);
  const to = { ArrowDown: index + 1, ArrowUp: index < 0 ? -1 : index - 1, Home: 0, End: -1 }[event.key];
  if (to === undefined || !list.length) return;
  event.preventDefault();
  list[(to + list.length) % list.length].focus();
}

onMounted(() => document.addEventListener("pointerdown", outside, true));
onBeforeUnmount(() => {
  cancelAnimationFrame(following);
  document.removeEventListener("pointerdown", outside, true);
});
</script>

<template>
  <div v-if="base" ref="element" class="popover" :class="{ menu: currentPopover?.menu }" :style="position"
    :role="currentPopover?.menu ? 'menu' : 'dialog'" :aria-label="currentPopover?.label" tabindex="-1"
    @click.capture="clicked = currentPopover" @click="choose" @keydown="keys">
    <div v-show="!step" :key="base.id" class="contents">
      <ToolHost v-if="base.tool" :id="base.tool" kind="popover" />
      <component :is="base.body" v-else />
    </div>
    <template v-if="step">
      <button class="panel-back" @click="backPopover()"><Icon name="chevron_left" :size="19" />{{ step.label }}</button>
      <component :is="step.body" />
    </template>
  </div>
</template>
