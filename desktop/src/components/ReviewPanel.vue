<script setup lang="ts">
// Every comment and change as a tile of its own. What they are, and what is selected, is in
// lib/reviews.ts. The marks in the text are in lib/reviewMarks.ts.
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useHost } from "../lib/host";
import type { ReviewAction } from "../lib/overleaf";
import { age, authorName, diagnostic, reviewKey, type NewComment, type ReviewItem } from "../lib/review";
import {
  addAction, canAct, canDraft, drafts, dropDraft, filters, follow, goBack, groups, refresh, returnTo, review, select, startComment, unplaced,
  type Filter,
} from "../lib/reviews";
import { notify, state } from "../lib/state";
import Dropdown from "./Dropdown.vue";
import Icon from "./Icon.vue";
import MenuItem from "./MenuItem.vue";
import Panel from "./Panel.vue";
import ReviewDialog from "./ReviewDialog.vue";
import ReviewField from "./ReviewField.vue";
import ReviewTile from "./ReviewTile.vue";

const host = useHost();
const column = host.kind === "column";
const paused = computed(() => !!state.incognito);

const rows = computed<ReviewItem[]>(() => groups.value[review.filter]);
const index = computed(() => Math.max(0, rows.value.findIndex(item => reviewKey(item) === review.selected)));
const shown = computed(() => review.single ? rows.value.slice(index.value, index.value + 1) : rows.value);
/** One at a time shows one thing: a draft while it is selected, and otherwise a comment. */
const shownDrafts = computed(() => review.filter !== "Open" ? [] :
  review.single ? drafts.value.filter(draft => draft.key === review.selected) : drafts.value);

function choose(item: ReviewItem) {
  select(reviewKey(item));
  void follow(item.path);
}
function step(by: number) {
  choose(rows.value[(index.value + by + rows.value.length) % rows.value.length]);
}
function setFilter(name: Filter) {
  review.filter = name;
  review.selected = "";
  void nextTick(() => { if (scroller.value) scroller.value.scrollTop = 0; });
}
function toggleSingle() {
  review.single = !review.single;
  if (review.single && rows.value.length) choose(rows.value[index.value]);
}

// ---------------------------------------------------------------------------
// Keeping the selected tile in sight
// ---------------------------------------------------------------------------

const panel = ref<InstanceType<typeof Panel>>();
const scroller = computed(() => panel.value?.scroller);
const list = ref<HTMLElement>();
const tileOf = (key: string) => [...list.value?.children ?? []].find(el => (el as HTMLElement).dataset.key === key) as HTMLElement | undefined;

/** Measures the layout and not the screen, because the panel may still be growing. */
function showTile(key = review.selected) {
  const tile = tileOf(key);
  const view = scroller.value;
  if (!tile || !view) return;
  const style = getComputedStyle(view);
  const above = parseFloat(style.scrollPaddingTop) || 8;
  const below = parseFloat(style.scrollPaddingBottom) || 8;
  const top = tile.offsetTop - (tile.offsetParent === view ? 0 : view.offsetTop);
  const last = top + tile.offsetHeight + below - view.clientHeight;
  view.scrollTop = Math.min(Math.max(view.scrollTop, last), top - above);
}
// The tile that was open closes, which must not move the one that was clicked.
watch(() => review.selected, async key => {
  const before = tileOf(key)?.offsetTop;
  await nextTick();
  const after = tileOf(key)?.offsetTop;
  if (scroller.value && before !== undefined && after !== undefined) scroller.value.scrollTop += after - before;
  showTile(key);
});

// A new comment is ready to type in as soon as it is there.
const fields = new Map<string, InstanceType<typeof ReviewField>>();
watch([() => review.selected, list], () => void nextTick(() => fields.get(review.selected)?.focus()), { flush: "post", immediate: true });

function leaveDraft(key: string) {
  if (!state.reviewDrafts.has(key)) dropDraft(key);
  scroller.value?.focus({ preventScroll: true });
}

// ---------------------------------------------------------------------------
// Asking before anything is sent
// ---------------------------------------------------------------------------

const pending = ref<InstanceType<typeof ReviewDialog>["$props"]>();
const said = ref("");
let quiet: ReturnType<typeof setTimeout> | undefined;
function say(text: string) {
  clearTimeout(quiet);
  said.value = text;
  quiet = setTimeout(() => { said.value = ""; }, 2400);
}

function ask(item: ReviewItem, kind: "reply" | "resolve" | "reopen" | "accept" | "reject", draft?: string) {
  if (!canAct.value) return;
  if ("threadId" in item) {
    const id = item.threadId;
    const shared = { quote: item.selectedText, path: item.path, author: authorName(item.messages[0]?.user ?? null), draft };
    if (kind === "reply") pending.value = { ...shared, action: { kind, id, body: state.reviewDrafts.get(draft!)!.trim() } };
    else pending.value = { ...shared, action: { kind, id } };
  } else if (kind !== "reply") {
    pending.value = { action: { kind, id: item.id }, quote: item.text, path: item.path, author: authorName(item.author), change: item.kind };
  }
}
function askToAdd(draft: NewComment) {
  const action = canAct.value && addAction(draft);
  if (action) pending.value = { action, quote: draft.text, path: draft.path, draft: draft.key };
}
function done(action: ReviewAction) {
  pending.value = undefined;
  const words = { add: "Comment posted", reply: "Reply posted", resolve: "Thread resolved", reopen: "Thread reopened", accept: "Change accepted", reject: "Change rejected" };
  say(words[action.kind]);
}

// ---------------------------------------------------------------------------
// Reading from Overleaf
// ---------------------------------------------------------------------------

const now = ref(Date.now());
const problem = computed(() => {
  const error = review.error;
  switch (error?.kind) {
    case undefined: return "";
    case "setup":
    case "folder": return error.message;
    case "unlinked":
    case "noProject": return "This folder is no longer linked to Overleaf.";
    case "signInRequired": return "Your Overleaf session expired.";
    case "invalidResponse": return "Couldn’t read the review data from olcli.";
    case "timeout": return "Overleaf took too long to respond.";
    default: return "Couldn’t reach Overleaf.";
  }
});
/** Says how old the list is whenever it may not be what Overleaf has. */
const standing = computed(() => {
  if (!review.data || review.live && !paused.value) return said.value;
  const checked = `Last checked ${age(review.data.refreshed, now.value)}`;
  return `${paused.value ? "Local only" : review.busy ? "Checking…" : "Read-only"} · ${checked}`;
});

async function update() {
  await refresh();
  if (canAct.value) say("Updated just now");
}
async function copyReport() {
  if (review.error?.kind !== "invalidResponse") return;
  try {
    await navigator.clipboard.writeText(diagnostic(review.error));
    say("Report copied");
  } catch {
    notify("Could not copy the report", "error");
  }
}

watch(paused, () => void refresh());
function onFocus() {
  if (paused.value || pending.value || review.error?.kind === "signInRequired") return;
  if (!review.live || Date.now() - review.checkedAt > 30_000) void refresh();
}
const clock = setInterval(() => { now.value = Date.now(); }, 30_000);
onMounted(() => {
  window.addEventListener("focus", onFocus);
  showTile();
  void refresh();
});
onBeforeUnmount(() => {
  clearInterval(clock);
  clearTimeout(quiet);
  window.removeEventListener("focus", onFocus);
  if (review.blankDraft) dropEmpty();
});
function dropEmpty() {
  if (state.reviewDrafts.has(review.blankDraft)) review.blankDraft = "";
  else dropDraft(review.blankDraft);
}
</script>

<template>
  <Panel ref="panel" title="Overleaf review" class="review"
    :class="{ 'classic-review w-[clamp(300px,26vw,410px)] shrink-0 border-r border-divider bg-toolbar text-surface-fg': column }">
    <template #controls>
      <div class="controls" :class="{ column }">
        <Dropdown label="Show" :width="190">
          <template #trigger="{ toggle, open }">
            <button class="filter" title="Choose what to show" aria-haspopup="menu" :aria-expanded="open" @click="toggle">
              {{ review.filter }}<Icon name="expand_more" :size="15" />
            </button>
          </template>
          <MenuItem v-for="name in filters" :key="name" :checked="name === review.filter" @select="setFilter(name)">
            {{ name }}<template v-if="review.data"> · {{ groups[name].length }}</template>
          </MenuItem>
        </Dropdown>
        <span class="flex-1" />
        <template v-if="review.single && rows.length > 1">
          <button class="tool" title="Previous" @click="step(-1)"><Icon name="chevron_left" :size="19" /></button>
          <button class="tool" title="Next" @click="step(1)"><Icon name="chevron_right" :size="19" /></button>
        </template>
        <button v-if="review.passage && canDraft" class="tool" title="Comment on selection" @click="startComment"><Icon name="add_comment" :size="18" /></button>
        <Dropdown label="Review actions" :width="214">
          <template #trigger="{ toggle, open }">
            <button class="tool" title="Review actions" aria-haspopup="menu" :aria-expanded="open" @click="toggle"><Icon name="more_horiz" :size="19" /></button>
          </template>
          <MenuItem v-if="returnTo" icon="arrow_back" @select="goBack">Return to {{ returnTo.split("/").pop() }}</MenuItem>
          <MenuItem :icon="review.single ? 'view_agenda' : 'crop_portrait'" @select="toggleSingle">{{ review.single ? "Show all" : "One at a time" }}</MenuItem>
          <MenuItem v-if="!paused" icon="refresh" :disabled="review.busy" @select="update">Refresh</MenuItem>
        </Dropdown>
      </div>
    </template>

    <div :class="{ 'px-2.5 pb-4': column }">
    <div v-if="problem && !paused" role="alert" class="note">
      {{ problem }}
      <button v-if="review.error?.kind === 'signInRequired'" class="action" :disabled="review.busy" @click="refresh(true)">Sign in</button>
      <button v-else-if="review.error?.kind === 'invalidResponse'" class="action" @click="copyReport">Copy report</button>
      <button v-else class="action" :disabled="review.busy" @click="update">Try again</button>
    </div>
    <p v-if="standing" role="status" class="note" :title="review.data ? new Date(review.data.refreshed).toLocaleString() : undefined">{{ standing }}</p>
    <p v-if="review.data?.cacheFailed" role="alert" class="note">Couldn’t save this review for offline use.</p>

    <div ref="list">
      <article v-for="draft in shownDrafts" :key="draft.key" :data-key="draft.key" class="review-tile" :class="{ selected: draft.key === review.selected }"
        @focusin="review.blankDraft = draft.key">
        <button type="button" class="jump" @click="select(draft.key); follow(draft.path)">
          <span class="cite" :class="{ placed: !unplaced.has(draft.key) }">“{{ draft.text.trim() }}”</span>
        </button>
        <ReviewField :ref="el => { el ? fields.set(draft.key, el as InstanceType<typeof ReviewField>) : fields.delete(draft.key) }"
          :draft="draft.key" label="Add a comment" :disabled="!canAct || !addAction(draft)" @send="askToAdd(draft)" @leave="leaveDraft(draft.key)" />
        <p v-if="unplaced.has(draft.key)" class="more">This passage has changed. Select it again to comment on it.</p>
        <div class="line"><button type="button" class="quiet" @click="dropDraft(draft.key)">Discard</button></div>
      </article>
      <ReviewTile v-for="item in shown" :key="reviewKey(item)" :data-key="reviewKey(item)" :item="item" :project="review.data!.projectId"
        :selected="reviewKey(item) === review.selected" :unplaced="unplaced.has(reviewKey(item))"
        @choose="choose(item)" @ask="(kind, draft) => ask(item, kind, draft)" />
    </div>

    <p v-if="review.data && !rows.length && !shownDrafts.length" class="note">
      {{ review.filter === "Changes" ? "No tracked changes" : `No ${review.filter.toLowerCase()} comments` }}
    </p>
    <p v-else-if="!review.data && paused" role="status" class="note">No saved comments. They load when Incognito ends.</p>
    <p v-else-if="!review.data && review.busy" role="status" class="note">Loading comments…</p>
    </div>

    <ReviewDialog v-if="pending" v-bind="pending" @close="pending = undefined" @done="done" />
  </Panel>
</template>

<style>
.review-tile {
  margin:0 2px 10px; padding:12px; border-radius:14px; font-size:14px; line-height:1.5;
  background:var(--tile); box-shadow:0 0 0 1px var(--tile-edge);
}
.review-tile:not(.selected):hover { box-shadow:0 0 0 1px var(--panel-edge); }
.review-tile.selected { box-shadow:0 0 0 2px var(--mark-edge); }
.review-tile.selected.change { box-shadow:0 0 0 2px var(--focus); }
.review-tile .jump { display:block; width:100%; text-align:left; border-radius:6px; }
.review-tile .who { display:flex; align-items:center; gap:8px; font-size:13px; }
.review-tile .who b { min-width:0; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; font-weight:600; }
.review-tile .when { flex:none; margin-left:auto; color:var(--muted-ink); font-size:12px; font-variant-numeric:tabular-nums; }
.review-tile .face {
  display:grid; flex:none; width:24px; height:24px; place-items:center; border-radius:50%;
  color:hsl(var(--h) 55% 24%); background:hsl(var(--h) 45% 86%); font:600 10px/1 -apple-system, system-ui, sans-serif;
}
.dark .review-tile .face { color:hsl(var(--h) 60% 90%); background:hsl(var(--h) 32% 34%); }
.review-tile .cite {
  display:block; width:fit-content; max-width:100%; margin:9px 0 6px; overflow:hidden; text-overflow:ellipsis; white-space:nowrap;
  color:var(--muted-ink); font-size:12.5px; line-height:1.4;
}
.review-tile .cite.placed { padding:1px 5px; border-radius:4px; color:var(--ink); background:var(--mark); }
.review-tile .jump > .cite:first-child { margin-top:0; }
.review-tile.selected .cite { display:-webkit-box; white-space:normal; -webkit-box-orient:vertical; -webkit-line-clamp:5; }
.review-tile .said { display:block; white-space:pre-wrap; }
.review-tile:not(.selected) .said { display:-webkit-box; overflow:hidden; -webkit-box-orient:vertical; -webkit-line-clamp:8; }
.review-tile ins { color:var(--action-ink); text-decoration:underline; text-underline-offset:3px; }
.review-tile del { color:var(--bad); }
.review-tile .more { display:flex; gap:8px; margin-top:8px; color:var(--muted-ink); font-size:12px; }
.review-tile .draft { color:var(--action-ink); font-size:12px; font-weight:600; }
.review-tile .where { display:flex; max-width:100%; align-items:center; margin-top:8px; white-space:pre; color:var(--action-ink); font-size:12.5px; font-weight:500; }
.review-tile .context { margin-top:6px; color:var(--muted-ink); font-size:12.5px; white-space:pre-wrap; }
.review-tile .context strong { color:var(--ink); font-weight:500; }
.review-tile .reply { margin-top:16px; }
.review-tile .reply p { margin:5px 0 0 32px; white-space:pre-wrap; }
.review-tile .line { display:flex; align-items:center; gap:14px; margin-top:10px; font-size:13px; }
.review-tile .line:empty { display:none; }
.review-tile .line .draft { font-size:13px; }
:is(.review, .review-tile) .action { color:var(--action-ink); font-weight:600; }
.review-tile .quiet { color:var(--muted-ink); }
:is(.review, .review-tile) :is(.action, .quiet):hover { text-decoration:underline; text-underline-offset:3px; }
.classic-review { --tile:var(--surface); --tile-edge:var(--surface-border); }
.classic-review .panel-actions { margin-top:15px; }
</style>

<style scoped>
.controls { display:flex; min-width:0; flex:1; align-items:center; gap:2px; }
.controls.column { flex:none; height:44px; padding:0 8px; }
.filter { display:flex; height:28px; align-items:center; gap:4px; padding:0 6px 0 8px; border-radius:14px; color:var(--muted-ink); font-size:13px; font-weight:550; }
.tool { display:grid; width:28px; height:28px; place-items:center; border-radius:50%; color:var(--muted-ink); }
:is(.filter, .tool):is(:hover, [aria-expanded=true]) { color:var(--ink); background:var(--hover); }
.note { margin:0 6px 12px; color:var(--muted-ink); font-size:12.5px; }
.note .action { margin-left:4px; }
</style>
