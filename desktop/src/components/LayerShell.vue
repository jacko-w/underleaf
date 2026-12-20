<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, useId, watch } from "vue";
import { nativeGlassActive } from "../lib/nativeGlass";
import { panelOutline } from "../lib/glass";
import type { panelPosition, Tool } from "../lib/layers";

const props = defineProps<{
  panel: ReturnType<typeof panelPosition> & { id: Tool };
  open: boolean;
  height: number;
}>();
const emit = defineEmits<{ folded: [] }>();
const rim = useId();
const shell = ref<HTMLElement>();
const measured = ref(0);
const progress = ref(0);
const reduced = matchMedia("(prefers-reduced-motion: reduce)");
let observer: ResizeObserver;
let frame = 0;
let velocity = 0;

// Keep the previous side and size during dismissal, even as priority restores the desk.
const shape = computed<typeof props.panel>(previous => props.open || !previous ? props.panel : previous);
const join = computed(() => shape.value.center - shape.value.top);
const outline = computed(() => panelOutline(shape.value.width, measured.value, join.value, progress.value, 24));
const reveal = computed(() => {
  const p = Math.min(1, progress.value);
  if (nativeGlassActive.value) {
    if (progress.value === 1) return;
    return {
      transform: "scale(" + progress.value + ")",
      transformOrigin: (shape.value.right ? "-9px " : "calc(100% + 9px) ") + (join.value - 9) + "px",
      opacity: Math.max(0, (p - .55) / .45),
    };
  }
  if (p === 1) return;
  const inset = (1 - p) * 100 + "%";
  const [left, right] = shape.value.right ? [0, inset] : [inset, 0];
  const top = (1 - p) * join.value + "px";
  const bottom = (1 - p) * (measured.value - join.value) + "px";
  return {
    opacity: Math.max(0, (p - .62) / .38),
    clipPath: `inset(${top} ${right} ${bottom} ${left} round 18px)`,
  };
});

function animate() {
  cancelAnimationFrame(frame);
  const target = props.open ? 1 : 0;
  const stiffness = props.open ? 390 : 340;
  const damping = props.open ? 27 : 29;
  let last = performance.now();
  function tick(now: number) {
    // Small integration steps keep the spring stable across different refresh rates.
    let remaining = Math.min(now - last, 48) / 1000;
    last = now;
    let x = progress.value;
    while (remaining > 0) {
      const dt = Math.min(remaining, 1 / 120);
      velocity += ((target - x) * stiffness - velocity * damping) * dt;
      x += velocity * dt;
      remaining -= dt;
    }
    if (reduced.matches || (!target && x <= 0) || (Math.abs(x - target) < 0.001 && Math.abs(velocity) < 0.04)) {
      velocity = 0;
      progress.value = target;
      if (!target) emit("folded");
      return;
    }
    progress.value = Math.max(0, x);
    frame = requestAnimationFrame(tick);
  }
  tick(last);
}

onMounted(() => {
  const element = shell.value!;
  measured.value = element.offsetHeight;
  observer = new ResizeObserver(() => { measured.value = element.offsetHeight; });
  observer.observe(element);
  animate();
});
watch(() => props.open, animate);
onBeforeUnmount(() => {
  cancelAnimationFrame(frame);
  observer.disconnect();
});
</script>

<template>
  <section ref="shell" class="layer" :inert="!open" :class="{ overlay: !shape.outside }"
    :style="{ left: panel.anchor+'px', marginLeft: (shape.x - shape.anchor)+'px', top: shape.top+'px', width: shape.width+'px',
      maxHeight: height-shape.top-(panel.id === 'pdf' ? 14 : 66)+'px', minHeight: join+32+'px' }">
    <div class="glass-frame" :style="{ transform: 'scale(' + progress + ')',
      transformOrigin: (shape.right ? 'left ' : 'right ') + join + 'px' }" />
    <div v-if="!nativeGlassActive" class="skin" :class="{ mirror: !shape.right }">
      <svg class="shadow" width="100%" height="100%" aria-hidden="true">
        <path :d="outline" fill="#203b31" />
      </svg>
      <div class="material" :style="{ clipPath: 'path(&quot;' + outline + '&quot;)' }" />
      <svg width="100%" height="100%" aria-hidden="true">
        <defs>
          <linearGradient :id="rim" x1="0" x2="0.35" y1="0" y2="1">
            <stop stop-color="white" />
            <stop offset="0.45" stop-color="#ffffff" stop-opacity=".48" />
            <stop offset="1" stop-color="#849592" stop-opacity=".23" />
          </linearGradient>
        </defs>
        <path :d="outline" fill="none" stroke="#81868d" stroke-width="1.8" />
        <path :d="outline" fill="none" :stroke="'url(#'+rim+')'" stroke-width=".75" />
      </svg>
    </div>
    <div class="contents" :style="reveal">
      <slot />
    </div>
  </section>
</template>

<style scoped>
.layer {
  position:absolute; display:flex; flex-direction:column; padding:9px;
  transition:left .28s ease; pointer-events:auto;
}
.layer[inert] { pointer-events:none; }
.layer[inert] :deep(*) { pointer-events:none; }
.skin {
  position:absolute; inset:-24px -24px -24px -51px; pointer-events:none;
}
.skin.mirror { inset:-24px -51px -24px -24px; transform:scaleX(-1); }
.skin svg { position:absolute; overflow:visible; }
.material {
  position:absolute; inset:0;
  background:#e6e8eb;
}
.glass-frame { position:absolute; inset:0; pointer-events:none; }
.native-glass .glass-frame {
  border-radius:24px;
  background:linear-gradient(120deg, #26e8cd2b, #5cf57c19 48%, #d9fa4740);
  -webkit-backdrop-filter:blur(5px) saturate(135%);
  backdrop-filter:blur(5px) saturate(135%);
}
.shadow { opacity:.105; filter:blur(8px); translate:0 4px; }
.overlay .shadow { opacity:.18; filter:blur(13px); }


.contents { display:flex; flex-direction:column; min-height:0; flex:1 1 auto; position:relative; }
@media (prefers-reduced-motion: reduce) { .layer { transition:none; } }
</style>
