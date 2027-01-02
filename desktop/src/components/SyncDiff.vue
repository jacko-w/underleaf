<script setup lang="ts">
// Two texts as one, line by line: what goes in red, what comes in green, and long stretches that
// stay the same folded away. Changed words stand out in lines that were only partly rewritten.
import { computed, reactive } from "vue";
import { diffLines, diffWordsWithSpace } from "diff";
import { lines } from "../lib/documentSync";
import Icon from "./Icon.vue";

const props = withDefaults(defineProps<{
  before: string;
  after: string;
  beforeLine?: number;
  afterLine?: number;
  /** Prose reads better outside a monospaced font. */
  prose?: boolean;
  /** Something follows directly above or below, so the lines beside it stay in view. */
  above?: boolean;
  below?: boolean;
}>(), { beforeLine: 1, afterLine: 1 });

interface Piece { text: string; changed?: boolean }
interface Line { number: number; pieces: Piece[] }
interface Block { sign?: "+" | "−"; lines: Line[]; folded: Line[]; tail: Line[]; first?: boolean }

/** Lines of one added or removed stretch before the rest folds. */
const LONG = 400;

/** The words that differ between two versions of a line, unless most of it does. */
function words(before: string, after: string): [Piece[], Piece[]] | undefined {
  const parts = diffWordsWithSpace(before, after, { timeout: 30 });
  const same = parts?.reduce((sum, part) => sum + (part.added || part.removed ? 0 : part.value.length), 0) ?? 0;
  if (!parts || same < Math.max(before.length, after.length) * .35) return;
  const side = (skip: "added" | "removed") => parts.filter(part => !part[skip])
    .map(part => ({ text: part.value, changed: part.added || part.removed }));
  return [side("added"), side("removed")];
}

const blocks = computed<Block[] | undefined>(() => {
  const changes = diffLines(props.before, props.after, { timeout: 200 });
  if (!changes) return;
  let before = props.beforeLine;
  let after = props.afterLine;
  const made = changes.map(({ added, removed, value }, i): Block => {
    const all = lines(value).map((text, n): Line =>
      ({ number: (removed ? before : after) + n, pieces: [{ text: text.replace(/\n$/, "") }] }));
    if (!added) before += all.length;
    if (!removed) after += all.length;
    const changed = added || removed;
    const start = changed ? LONG : i === 0 && !props.above ? 0 : 2;
    const end = changed || (i === changes.length - 1 && !props.below) ? all.length : all.length - 2;
    const fold = end - start >= 4;
    return {
      sign: added ? "+" : removed ? "−" : undefined,
      first: changed && !changes[i - 1]?.added && !changes[i - 1]?.removed,
      lines: fold ? all.slice(0, start) : all,
      folded: fold ? all.slice(start, end) : [],
      tail: fold ? all.slice(end) : [],
    };
  });
  made.forEach((block, i) => {
    const next = made[i + 1];
    if (block.sign !== "−" || next?.sign !== "+" || block.lines.length !== next.lines.length) return;
    block.lines.forEach((line, n) => {
      const pair = words(line.pieces[0].text, next.lines[n].pieces[0].text);
      if (pair) [line.pieces, next.lines[n].pieces] = pair;
    });
  });
  return made;
});

/** Folded lines are only drawn once they have been asked for. */
const opened = reactive(new Set<number>());
const parts = (block: Block) => [
  { lines: block.lines }, { lines: block.folded, folded: true }, { lines: block.tail },
].filter(part => part.lines.length);
</script>

<template>
  <div v-if="blocks" class="comparison" :class="{ prose }">
    <div v-for="(block, i) in blocks" :key="i" class="block" :data-sign="block.sign" :data-change="block.first || undefined">
      <template v-for="(part, n) in parts(block)" :key="n">
        <button v-if="part.folded && !opened.has(i)" class="fold" @click="opened.add(i)">
          {{ part.lines.length.toLocaleString() }} {{ block.sign ? "more" : "unchanged" }} lines<Icon name="unfold_more" :size="15" />
        </button>
        <template v-else>
          <div v-for="line in part.lines" :key="line.number" class="line">
            <span class="number" aria-hidden="true">{{ line.number }}</span>
            <span class="sign">{{ block.sign }}</span>
            <component :is="block.sign === '+' ? 'ins' : block.sign ? 'del' : 'span'" class="text">
              <template v-for="(piece, p) in line.pieces" :key="p"><mark v-if="piece.changed">{{ piece.text }}</mark><template v-else>{{ piece.text }}</template></template>
            </component>
          </div>
        </template>
      </template>
    </div>
  </div>
  <div v-else class="comparison" :class="{ prose }">
    <p class="fold">Too different to compare line by line. This is the new text.</p>
    <p class="whole">{{ after }}</p>
  </div>
</template>

<style scoped>
.comparison { font:12.5px/1.65 var(--font-mono); user-select:text; -webkit-user-select:text; }
.comparison.prose { font:14px/1.6 Inter, -apple-system, system-ui, sans-serif; }
.block[data-sign] { margin-block:2px; }
.block[data-sign] > .line:first-child { border-radius:8px 8px 0 0; }
.block[data-sign] > .line:last-child { border-radius:0 0 8px 8px; }
.block[data-sign] > .line:only-child { border-radius:8px; }
.line { display:grid; grid-template-columns:38px 15px minmax(0, 1fr); padding:3px 10px 3px 0; }
.number {
  padding-right:10px; text-align:right; font:11px/1 var(--font-mono); line-height:22px; color:var(--muted-ink); font-variant-numeric:tabular-nums;
  user-select:none; -webkit-user-select:none;
}
.sign { font-weight:600; }
.text { white-space:pre-wrap; overflow-wrap:anywhere; text-decoration:none; }
mark { color:inherit; border-radius:3px; }
[data-sign="+"] .line { background:color-mix(in srgb, #138654 15%, transparent); }
[data-sign="−"] .line { background:color-mix(in srgb, #c23b2e 13%, transparent); }
[data-sign="+"] :is(.sign, .number) { color:var(--action-ink); }
[data-sign="−"] :is(.sign, .number) { color:var(--bad); }
[data-sign="+"] mark { background:color-mix(in srgb, #138654 30%, transparent); }
[data-sign="−"] mark { background:color-mix(in srgb, #c23b2e 27%, transparent); }
.fold { display:block; margin:3px 0; padding:5px 10px 5px 53px; border-radius:8px; font:12px/1.5 Inter, -apple-system, system-ui, sans-serif; color:var(--muted-ink); text-align:left; }
button.fold { display:flex; width:100%; align-items:center; gap:4px; }
button.fold:hover { color:var(--ink); background:var(--hover); }
.whole { padding:0 10px; white-space:pre-wrap; overflow-wrap:anywhere; }
</style>
