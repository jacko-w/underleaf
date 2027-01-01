// Moves the desk from one scene to the next on a single clock: the paper, both rails, the panels
// and their outlines are all drawn from the same frame.
import { onBeforeUnmount, watch } from "vue";
import { desk, frame, giveFocus, scene } from "./desk";
import { between, duration, settled } from "./layers";

export function useMotion() {
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  let running = 0;
  let width = 0;

  function stop() {
    cancelAnimationFrame(running);
    frame.value = settled(scene.value);
  }

  watch(scene, (to, from) => {
    cancelAnimationFrame(running);
    // Following the window is not a move.
    const resized = width !== desk.width;
    width = desk.width;
    if (resized || !from || reduced.matches) return stop();
    const length = duration(from, to);
    const began = performance.now();
    const tick = (now: number) => {
      const elapsed = Math.max(0, now - began);
      frame.value = between(from, to, elapsed);
      if (elapsed < length) running = requestAnimationFrame(tick);
    };
    tick(began);
  }, { immediate: true });
  watch(frame, giveFocus, { flush: "post" });
  onBeforeUnmount(stop);
}
