import { ref } from "vue";
import { invoke } from "@tauri-apps/api/core";

export const nativeGlassActive = ref(false);

// AppKit draws beneath the transparent webview. Only geometry crosses the bridge.
type Frame = [number, number, number, number, number];

function surface(element: HTMLElement): Frame {
  const { x, y, width, height } = element.getBoundingClientRect();
  return [x, y, width, height, Math.min(width / 2, height / 2, 24)];
}

// Expose the native material where a panel overlaps an otherwise opaque document.
function maskOverlaps(element: HTMLElement, panels: Frame[]) {
  const rect = element.getBoundingClientRect();
  const holes = panels.filter(([x, y, w, h]) =>
    x < rect.right && x + w > rect.left && y < rect.bottom && y + h > rect.top);
  if (!holes.length) {
    element.style.removeProperty("mask-image");
    return;
  }
  const cuts = holes.map(([x, y, w, h, r]) =>
    `<rect x="${x - rect.left}" y="${y - rect.top}" width="${w}" height="${h}" rx="${r}"/>`).join("");
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${rect.width}" height="${rect.height}">
    <mask id="m"><rect width="100%" height="100%" fill="white"/>${cuts}</mask>
    <rect width="100%" height="100%" mask="url(#m)"/></svg>`;
  element.style.maskImage = `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;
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
    if (!frame && !pending) frame = requestAnimationFrame(update);
  }

  async function update() {
    frame = 0;
    dirty = false;
    const panels = Array.from(desk.querySelectorAll<HTMLElement>(".glass-frame"))
      .filter(el => el.getBoundingClientRect().width > 1)
      .sort((a, b) => Number(b.parentElement!.style.zIndex) - Number(a.parentElement!.style.zIndex));
    const frames = panels.map(surface);
    const buttons = Array.from(desk.querySelectorAll<HTMLElement>(".point:not(.ghost), .corner button"));
    const width = window.innerWidth;
    const height = window.innerHeight;
    // AppKit uses bottom-left coordinates. Keep the shortcut first in each
    // container so it stays mounted while its panel grows and retracts.
    function nativeFrame([x, y, w, h, radius]: Frame): Frame {
      return [x, height - y - h, w, h, radius];
    }
    const groups = buttons.map(button => {
      const index = panels.findIndex(panel => panel.parentElement!.dataset.layer === button.dataset.tool);
      const panel = index < 0 ? [0, 0, 0, 0, 0] : nativeFrame(frames[index]);
      return [nativeFrame(surface(button)), panel];
    });
    const signature = JSON.stringify([width, groups, panels.map(el => el.parentElement!.dataset.layer)]);
    if (signature !== previous) {
      pending = true;
      const ok = await invoke<boolean>("layer_glass", { width, groups })
        .catch(() => false);
      pending = false;
      if (disposed) return;
      if (!ok) return stop();
      previous = signature;
      nativeGlassActive.value = true;
      workspace.classList.add("native-glass");
      for (const el of paper) maskOverlaps(el, frames);
      panels.forEach((panel, i) => maskOverlaps(panel.parentElement!, frames.slice(0, i)));
    }
    if (dirty || desk.getAnimations({ subtree: true }).some(a => a instanceof CSSTransition && a.playState === "running")) schedule();
  }

  const observer = new MutationObserver(schedule);
  const sizes = new ResizeObserver(schedule);
  function stop() {
    if (disposed) return;
    disposed = true;
    cancelAnimationFrame(frame);
    observer.disconnect();
    sizes.disconnect();
    desk.removeEventListener("transitionrun", schedule);
    desk.removeEventListener("transitionend", schedule);
    nativeGlassActive.value = false;
    workspace.classList.remove("native-glass");
    for (const el of [...paper, ...desk.querySelectorAll<HTMLElement>(".layer")]) el.style.removeProperty("mask-image");
    void invoke("layer_glass", { width: window.innerWidth, groups: [] }).catch(() => {});
  }

  observer.observe(desk, { childList: true, subtree: true, attributes: true, attributeFilter: ["class", "style"] });
  sizes.observe(desk);
  desk.addEventListener("transitionrun", schedule);
  desk.addEventListener("transitionend", schedule);
  schedule();
  return stop;
}
