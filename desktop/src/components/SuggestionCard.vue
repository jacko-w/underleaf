<script setup lang="ts">
// One grammar suggestion, beside its word: what it would change and why, and the way to the next.
import { computed } from "vue";
import { openTool } from "../lib/desk";
import { acceptSuggestion, dismissSuggestion, grammar, stepSuggestion } from "../lib/grammarActions";
import { select } from "../lib/reviews";
import { editorBridge } from "../lib/state";
import Btn from "./Btn.vue";
import Icon from "./Icon.vue";

const at = computed(() => grammar.suggestions.findIndex(s => s.id === grammar.selected));
const shown = computed(() => grammar.suggestions[at.value]);
/** A comment or tracked change on the same words, which this card covers. */
const reviewed = computed(() => shown.value && editorBridge.reviewOn?.(shown.value.from, shown.value.to)[0]);

function openReview() {
  select(reviewed.value!.key);
  openTool("review");
}

/** A held key or the second half of a double click must not act on the one that comes next. */
function once(event: MouseEvent, run: (id: number) => void) {
  if (event.detail < 2) run(shown.value!.id);
}
</script>

<template>
  <div v-if="shown" class="flex flex-col gap-1.5" @keydown.left.prevent="stepSuggestion(-1)" @keydown.right.prevent="stepSuggestion(1)"
    @keydown.enter="$event.repeat && $event.preventDefault()">
    <!-- The words come from a model, and are only ever shown as text. -->
    <div class="flex items-start gap-1">
      <p class="change" aria-live="polite">
        <template v-if="shown.replacement">
          <del>{{ shown.original }}</del><Icon name="arrow_forward" :size="16" /><ins>{{ shown.replacement }}</ins>
        </template>
        <template v-else>Remove <del>{{ shown.original }}</del></template>
      </p>
      <template v-if="grammar.suggestions.length > 1">
        <span class="count">{{ at + 1 }} of {{ grammar.suggestions.length }}</span>
        <button class="step" title="Previous suggestion (←)" aria-label="Previous suggestion" @click="stepSuggestion(-1)"><Icon name="chevron_left" :size="18" /></button>
        <button class="step" title="Next suggestion (→)" aria-label="Next suggestion" @click="stepSuggestion(1)"><Icon name="chevron_right" :size="18" /></button>
      </template>
    </div>
    <p v-if="shown.reason" class="text-surface-muted">{{ shown.reason }}</p>
    <div class="mt-1 flex items-center gap-1">
      <Btn v-if="reviewed" class="-ml-3.5" @click="openReview">{{ reviewed.kind === "comment" ? "Comment" : "Change" }}</Btn>
      <span class="flex-1" />
      <Btn @click="once($event, dismissSuggestion)">Dismiss</Btn>
      <Btn variant="primary" autofocus @click="once($event, acceptSuggestion)">Accept</Btn>
    </div>
  </div>
</template>

<style scoped>
.change { flex:1; min-width:0; padding-top:2px; font-size:14px; font-weight:600; overflow-wrap:anywhere; }
.change .material-symbols-outlined { margin:0 3px; vertical-align:-3px; color:var(--muted-ink); }
del { color:var(--muted-ink); font-weight:400; }
ins { text-decoration:none; }
.count { flex:none; padding:4px 1px 0 3px; font-size:11.5px; color:var(--muted-ink); font-variant-numeric:tabular-nums; }
.step { display:grid; flex:none; place-items:center; width:24px; height:26px; border-radius:50%; }
.step:hover { background:var(--hover); }
</style>
