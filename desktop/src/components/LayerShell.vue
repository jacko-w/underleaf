<script setup lang="ts">
// A panel's surface: one outline around it and its circle, and the content that appears inside.
import { computed } from "vue";
import { setPlace } from "../lib/desk";
import { edge, outline, tools, type Side, type Tool } from "../lib/layers";

const props = defineProps<{
  tool: Tool;
  side: Side;
  /** Left edge and size. */
  x: number;
  width: number;
  height: number;
  /** Centre of its circle, from the top of the window. */
  circle: number;
  /** The circle is on the panel's right. */
  mirrored: boolean;
  grown: number;
  leaving: boolean;
  /** Kept only for its reading position. */
  hidden: boolean;
}>();

const shape = computed(() => outline(props.width, props.height - 2 * edge, props.circle - edge, props.grown));
const reveal = computed(() => {
  const u = shape.value.revealed;
  if (u === 1) return;
  return {
    transform: `scale(${u})`,
    transformOrigin: `${props.mirrored ? "100%" : "0"} ${props.circle - edge}px`,
    opacity: Math.max(0, (u - .28) / .72),
  };
});
</script>

<template>
  <section :ref="hidden ? undefined : setPlace(`panel:${side}`)" class="layer" :class="side" :data-layer="tool" tabindex="-1"
    :aria-label="tools[tool].label" :inert="leaving || hidden"
    :style="{ left: x + 'px', width: width + 'px', visibility: hidden ? 'hidden' : undefined }">
    <svg class="skin" aria-hidden="true">
      <path :d="shape.path" :transform="mirrored ? `translate(${width} 0) scale(-1 1)` : undefined" />
    </svg>
    <div class="inside" :style="reveal"><slot /></div>
  </section>
</template>

<style scoped>
.layer { position:absolute; top:12px; bottom:12px; z-index:10; outline:none; pointer-events:auto; }
.layer[inert] { pointer-events:none; }
.skin { position:absolute; inset:0; width:100%; height:100%; overflow:visible; pointer-events:none; filter:var(--panel-shadow); }
.skin path { fill:var(--panel); stroke:var(--panel-edge); }
.inside { position:absolute; inset:0; border-radius:24px; font-size:14px; line-height:1.5; }
</style>
