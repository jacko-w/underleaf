import { shallowRef, watch } from "vue";
import { countWords, type WordCount } from "./latex";
import { state } from "./state";

const count = shallowRef<WordCount | null>(null);
let started = false;
let timer: ReturnType<typeof setTimeout> | undefined;

function recompute() {
  count.value = state.mainDocument ? countWords(state.mainDocument, state.texts) : null;
}

export function wordCountSummary(c: WordCount): string {
  const math = c.mathInline + c.mathDisplay;
  return `${c.words.toLocaleString()} words · ${c.headers} ${c.headers === 1 ? "header" : "headers"} · ${math} math · ${c.files} ${c.files === 1 ? "file" : "files"}`;
}

/** Shared debounced word count across the status bar, Layers badge, and breakdown panel. */
export function useWordCount() {
  if (!started) {
    started = true;
    watch(
      () => state.mainDocument,
      () => {
        clearTimeout(timer);
        recompute();
      },
      { immediate: true },
    );
    watch(
      () => [state.content, ...Object.values(state.texts)],
      () => {
        clearTimeout(timer);
        timer = setTimeout(recompute, 300);
      },
    );
  }
  return count;
}
