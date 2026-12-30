import { ref, watch } from "vue";
import { isDarkUi } from "./settings";
import { invoke } from "@tauri-apps/api/core";

export const nativeGlassActive = ref(false);

// The native bridge receives geometry and appearance only. The page and manuscript stay in WebKit.
type Frame = [number, number, number, number, number];

function surface(element: HTMLElement): Frame {
  const { x, y, width, height } = element.getBoundingClientRect();
  return [x, y, width, height, Math.min(width / 2, height / 2, 24)];
}

const maskCache = new WeakMap<HTMLElement, string>();

// Keep some live document pixels above the native backing. The panel blurs
// them in WebKit, leaving its own controls and labels in sharp focus.
function softenOverlaps(element: HTMLElement, panels: Frame[]) {
  const rect = element.getBoundingClientRect();
  const overlaps = panels.filter(([x, y, w, h]) =>
    x < rect.right && x + w > rect.left && y < rect.bottom && y + h > rect.top);
  if (!overlaps.length) {
    if (maskCache.has(element)) {
      maskCache.delete(element);
      element.style.removeProperty("mask-image");
    }
    return;
  }
  const shades = overlaps.map(([x, y, w, h, r]) =>
    `<rect x="${x - rect.left}" y="${y - rect.top}" width="${w}" height="${h}" rx="${r}" fill="black" fill-opacity=".66"/>`).join("");
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${rect.width}" height="${rect.height}">
    <mask id="m"><rect width="100%" height="100%" fill="white"/>${shades}</mask>
    <rect width="100%" height="100%" mask="url(#m)"/></svg>`;
  if (maskCache.get(element) === svg) return;
  maskCache.set(element, svg);
  element.style.maskImage = `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;
}

function hasRunningDeskTransitions(desk: HTMLElement): boolean {
  for (const child of desk.children) {
    for (const anim of child.getAnimations()) {
      if (anim instanceof CSSTransition && anim.playState === "running") return true;
    }
  }
  return false;
}

export function mountGlass(desk: HTMLElement) {
  const workspace = desk.parentElement!;
  const paper = workspace.querySelectorAll<HTMLElement>(".manuscript, .manuscript-row");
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
    const panels = Array.from(desk.querySelectorAll<HTMLElement>(".glass-frame"))
      .filter(el => el.getBoundingClientRect().width > 1)
      .sort((a, b) => Number(b.parentElement!.style.zIndex) - Number(a.parentElement!.style.zIndex));
    const frames = panels.map(surface);
    const shortcuts = Array.from(desk.querySelectorAll<HTMLElement>(".point:not(.ghost)"), surface);
    const clearButton = desk.querySelector<HTMLElement>(".corner button");
    const clear = clearButton ? surface(clearButton) : null;
    const width = window.innerWidth;
    const height = window.innerHeight;
    const dark = isDarkUi();
    const signature = JSON.stringify([width, height, frames, shortcuts, clear, dark]);
    if (signature !== previous) {
      pending = true;
      // AppKit measures from the bottom left. Use the CSS viewport height here
      // so the native title bar never enters the coordinate conversion.
      const nativeFrame = ([x, y, w, h, radius]: Frame) => [x, height - y - h, w, h, radius];
      const ok = await invoke<boolean>("layer_glass", {
        width, dark,
        frames: [...frames].reverse().concat(shortcuts).map(nativeFrame),
        clear: clear && nativeFrame(clear),
      })
        .catch(() => false);
      pending = false;
      if (disposed) return;
      if (!ok) return stop();
      previous = signature;
      nativeGlassActive.value = true;
      workspace.classList.add("native-glass");
      document.body.classList.add("native-glass-active");
      for (const el of paper) softenOverlaps(el, frames);
      panels.forEach((panel, i) => softenOverlaps(panel.parentElement!, frames.slice(0, i)));
    }
    if (dirty && !frame) void update();
    else if (hasRunningDeskTransitions(desk)) schedule();
  }

  const observer = new MutationObserver(changes => {
    let relevant = false;
    let springFrame = false;
    for (const c of changes) {
      const target = c.target;
      if (!(target instanceof Element)) continue;
      // Scrolling PDF pages, file tree updates and review cards live inside `.contents`
      // and never alter the panel frame geometry sent to AppKit.
      if (target.closest(".contents")) continue;
      relevant = true;
      if (target.matches(".glass-frame")) springFrame = true;
    }
    if (!relevant) return;
    // The spring already runs on an animation frame. Do not wait a second
    // frame before forwarding its position, or queue stale positions.
    if (springFrame) {
      dirty = true;
      cancelAnimationFrame(frame);
      frame = 0;
      void update();
    } else {
      schedule();
    }
  });
  const sizes = new ResizeObserver(schedule);
  const stopTheme = watch(isDarkUi, schedule);
  function stop() {
    if (disposed) return;
    disposed = true;
    cancelAnimationFrame(frame);
    observer.disconnect();
    sizes.disconnect();
    stopTheme();
    desk.removeEventListener("transitionrun", schedule);
    desk.removeEventListener("transitionend", schedule);
    nativeGlassActive.value = false;
    workspace.classList.remove("native-glass");
    document.body.classList.remove("native-glass-active");
    for (const el of [...paper, ...desk.querySelectorAll<HTMLElement>(".layer")]) {
      maskCache.delete(el);
      el.style.removeProperty("mask-image");
    }
    void invoke("layer_glass", { width: window.innerWidth, frames: [], clear: null, dark: isDarkUi() }).catch(() => {});
  }

  observer.observe(desk, { childList: true, subtree: true, attributes: true, attributeFilter: ["class", "style"] });
  sizes.observe(desk);
  desk.addEventListener("transitionrun", schedule);
  desk.addEventListener("transitionend", schedule);
  schedule();
  return stop;
}
