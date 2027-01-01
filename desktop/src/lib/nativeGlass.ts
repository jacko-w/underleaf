import { ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { deciding } from "./overlay";
import { isDarkUi } from "./settings";

export const nativeGlassActive = ref(false);

// Only the loose circles and Clear desk are glass. The native bridge receives their geometry and
// the appearance, and nothing else: the page and manuscript stay in WebKit.
type Frame = [number, number, number, number, number];

function surface(element: HTMLElement): Frame {
  const { x, y, width, height } = element.getBoundingClientRect();
  // AppKit measures from the bottom left.
  return [x, window.innerHeight - y - height, width, height, Math.min(width / 2, height / 2)];
}

/** `desk` holds the floating controls, `page` is made see-through above the native layer. */
export function mountGlass(desk: HTMLElement, page: HTMLElement) {
  let disposed = false;
  let frame = 0;
  let pending = false;
  let dirty = false;
  let previous = "";

  function schedule() {
    if (disposed) return;
    dirty = true;
    if (!frame) frame = requestAnimationFrame(update);
  }

  async function update() {
    frame = 0;
    if (pending || disposed) return;
    dirty = false;
    const frames = Array.from(desk.querySelectorAll<HTMLElement>("[data-glass]"), surface);
    // The native button is drawn above the page, so it has to go while a decision covers it.
    const button = deciding.value ? null : desk.querySelector<HTMLElement>("[data-glass-front]");
    const clear = button && surface(button);
    const width = window.innerWidth;
    const dark = isDarkUi();
    const signature = JSON.stringify([width, frames, clear, dark]);
    if (signature !== previous) {
      pending = true;
      const ok = await invoke<boolean>("layer_glass", { width, dark, frames, clear }).catch(() => false);
      pending = false;
      if (disposed) return;
      if (!ok) return stop();
      previous = signature;
      nativeGlassActive.value = true;
      page.classList.add("native-glass");
      page.classList.toggle("native-front", !!clear);
      document.body.classList.add("native-glass-active");
    }
    const moving = [...desk.querySelectorAll("[data-glass]")].some(el => el.getAnimations().some(a => a.playState === "running"));
    if (dirty || moving) schedule();
  }

  // Panels are opaque, so nothing that happens inside one matters here.
  const observer = new MutationObserver(changes => {
    if (changes.some(({ target }) => target instanceof Element && !target.closest(".layer"))) schedule();
  });
  const sizes = new ResizeObserver(schedule);
  const stopWatching = watch([isDarkUi, deciding], schedule);
  function stop() {
    if (disposed) return;
    disposed = true;
    cancelAnimationFrame(frame);
    observer.disconnect();
    sizes.disconnect();
    stopWatching();
    desk.removeEventListener("transitionrun", schedule);
    desk.removeEventListener("transitionend", schedule);
    nativeGlassActive.value = false;
    page.classList.remove("native-glass", "native-front");
    document.body.classList.remove("native-glass-active");
    void invoke("layer_glass", { width: window.innerWidth, frames: [], clear: null, dark: isDarkUi() }).catch(() => {});
  }

  observer.observe(desk, { childList: true, subtree: true, attributes: true, attributeFilter: ["class", "style"] });
  sizes.observe(desk);
  desk.addEventListener("transitionrun", schedule);
  desk.addEventListener("transitionend", schedule);
  schedule();
  return stop;
}
