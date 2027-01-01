// The Mac window has no title bar of its own: its three buttons sit in the page's first row,
// which starts after them where `html` has the class `window-controls`. Their place is set in
// tauri.macos.conf.json: centred 34 px from the top, ending 88 px from the left.
import { ref } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";

const onMac = navigator.platform.startsWith("Mac");
/** False in full screen, where macOS takes the buttons away. */
export const windowControls = ref(onMac);

export function followWindowControls() {
  const update = async () => {
    const full = onMac && await getCurrentWindow().isFullscreen().catch(() => false);
    windowControls.value = onMac && !full;
    document.documentElement.classList.toggle("window-controls", windowControls.value);
  };
  void update();
  let after: ReturnType<typeof setTimeout> | undefined;
  window.addEventListener("resize", () => {
    void update();
    // Entering and leaving full screen ends after the last resize.
    clearTimeout(after);
    after = setTimeout(update, 800);
  });
}
