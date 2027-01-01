<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { closeTool, showSource } from "../lib/desk";
import { useHost } from "../lib/host";
import { overleaf, type OverleafError, type Review, type ReviewAction } from "../lib/overleaf";
import { authorName, diagnostic, draftKey, reviewKey as itemKey, reviewTarget, type ReviewItem } from "../lib/review";
import { ancestors, editorBridge, fileKind, findNode, flushSave, notify, openFile, state, syncContentFromEditor } from "../lib/store";
import Dropdown from "./Dropdown.vue";
import MenuItem from "./MenuItem.vue";
import Panel from "./Panel.vue";
import ReviewDialog from "./ReviewDialog.vue";
import Icon from "./Icon.vue";

const host = useHost();
const compact = host.kind === "panel";

const initialSnapshot = state.reviewSnapshot?.root === state.info?.root ? state.reviewSnapshot : null;
const review = ref<Review | undefined>(initialSnapshot?.review);
const busy = ref(false);
const cached = ref(initialSnapshot?.cached ?? false);
const missing = ref(new Set<string>());
const error = ref<OverleafError>();
const active = ref("");
const pending = ref<{ action: ReviewAction; quote: string; change?: "insert" | "delete" }>();
// While local only, the saved review is shown and nothing is fetched or posted.
const paused = computed(() => !!state.incognito);
// Keep actions responsive during background refreshes when we already hold a live review.
const canAct = computed(() => !paused.value && !error.value && !cached.value && !!review.value);
const canDraft = computed(() => !!review.value && (paused.value || canAct.value));
const tabs = ["Open", "Resolved", "Changes"] as const;
const tab = ref<(typeof tabs)[number]>("Open");
const groups = computed(() => ({
  Open: review.value?.comments.filter((thread) => !thread.resolved) ?? [],
  Resolved: review.value?.comments.filter((thread) => thread.resolved) ?? [],
  Changes: review.value?.changes ?? [],
}));

const docSource = ref(state.content);
let sourceTimer: ReturnType<typeof setTimeout> | undefined;
watch(() => state.openPath, () => {
  clearTimeout(sourceTimer);
  docSource.value = state.content;
});
watch(() => state.content, (text) => {
  clearTimeout(sourceTimer);
  sourceTimer = setTimeout(() => { docSource.value = text; }, 200);
});

const unplaced = computed(() => {
  const keys = new Set(missing.value);
  for (const item of visible.value) {
    if (item.path === state.openPath && !reviewTarget(item, docSource.value, cached.value)) keys.add(itemKey(item));
  }
  return keys;
});

const page = ref(0);
const list = ref(false);
const items = computed<ReviewItem[]>(() => groups.value[tab.value]);
const visible = computed(() => compact && !list.value ? items.value.slice(page.value, page.value + 1) : items.value);
watch(items, (rows) => {
  const index = rows.findIndex(item => itemKey(item) === active.value);
  page.value = index >= 0 ? index : Math.min(page.value, Math.max(0, rows.length - 1));
});

function selectGroup(name: typeof tab.value) {
  tab.value = name;
  page.value = 0;
  active.value = "";
  list.value = false;
}

function step(delta: number) {
  page.value += delta;
  void jump(items.value[page.value]);
}

// Keep the last verified passages clickable after the layer closes.
watch([review, cached], () => {
  if (!compact || !review.value || closed) return;
  state.reviewMarks = [...groups.value.Open, ...groups.value.Changes];
  state.reviewCached = cached.value;
});
watch([review, () => state.selectedReview], () => {
  if (!compact || !state.selectedReview || !review.value) return;
  const group = state.selectedReview.startsWith("change:") ? "Changes" : "Open";
  const index = groups.value[group].findIndex(item => itemKey(item) === state.selectedReview);
  if (index < 0) return;
  selectGroup(group);
  page.value = index;
  active.value = state.selectedReview;
  state.selectedReview = "";
});

const problem = computed(() => {
  switch (error.value?.kind) {
    case "setup":
    case "folder":
      return error.value.message;
    case "unlinked":
    case "noProject":
      return "This folder is no longer linked to Overleaf.";
    case "signInRequired":
      return "Session expired.";
    case "invalidResponse":
      return "Couldn’t read the review data from olcli.";
    case "timeout":
      return "Overleaf took too long to respond.";
    default:
      return "Couldn’t refresh reviews. Check your connection and try again.";
  }
});

let closed = false;
let lastFetchedAt = initialSnapshot?.fetchedAt ?? 0;
const FOCUS_REFRESH_COOLDOWN_MS = 30_000;

function saveSnapshot(value: Review, isCached: boolean) {
  const root = state.info?.root;
  if (!root) return;
  lastFetchedAt = Date.now();
  state.reviewSnapshot = { root, review: value, fetchedAt: lastFetchedAt, cached: isCached };
}

function showSaved() {
  cached.value = !!review.value;
  error.value = undefined;
}
watch(paused, on => {
  if (on) showSaved();
  else void refresh();
});

async function refresh(signIn = false) {
  if (busy.value) return;
  busy.value = true;
  try {
    if (!review.value) {
      const saved = await overleaf.cachedReview().catch(() => null);
      if (saved) {
        review.value = saved;
        cached.value = true;
      }
    }
    if (paused.value) {
      showSaved();
      return;
    }
    if (signIn) await overleaf.signIn();
    if (closed) return;
    const fresh = await overleaf.review();
    if (closed) return;
    review.value = fresh;
    cached.value = false;
    missing.value.clear();
    error.value = undefined;
    saveSnapshot(fresh, false);
  } catch (reason) {
    if ((reason as OverleafError).kind === "incognito") {
      showSaved();
      return;
    }
    cached.value = !!review.value;
    error.value = reason as OverleafError;
    if (review.value) saveSnapshot(review.value, true);
  } finally {
    busy.value = false;
  }
}

function onFocus() {
  if (paused.value || pending.value || error.value?.kind === "signInRequired") return;
  if (!cached.value && Date.now() - lastFetchedAt < FOCUS_REFRESH_COOLDOWN_MS) return;
  void refresh();
}

onMounted(() => {
  window.addEventListener("focus", onFocus);
  void refresh();
});
onBeforeUnmount(() => {
  closed = true;
  clearTimeout(sourceTimer);
  if (compact) {
    state.selectedReview = "";
    state.ui.commentSelection = null;
  }
  window.removeEventListener("focus", onFocus);
});

watch([canDraft, () => state.ui.commentSelection, error], () => {
  if (!compact || !state.ui.commentSelection) return;
  if (!canDraft.value && !error.value) return;
  const { path, text, position } = state.ui.commentSelection;
  state.ui.commentSelection = null;
  const selection = editorBridge.selection?.();
  if (canDraft.value && path === state.openPath && position === selection?.position && text === selection.text) newComment();
}, { immediate: true });

function newComment() {
  const selection = editorBridge.selection?.();
  if (state.openKind !== "text" || !state.openPath || !selection?.text.trim()) {
    notify("Select a passage in the source editor first.");
    return;
  }
  pending.value = {
    action: { kind: "add", path: state.openPath, ...selection, body: "" },
    quote: selection.text,
  };
}

function respond(item: ReviewItem, kind: "reply" | "resolve" | "reopen" | "accept" | "reject") {
  if ("threadId" in item) {
    const id = item.threadId;
    const quote = item.selectedText;
    if (kind === "reply") pending.value = { action: { kind, id, body: "" }, quote };
    if (kind === "resolve" || kind === "reopen") pending.value = { action: { kind, id }, quote };
  } else if (kind === "accept" || kind === "reject") {
    pending.value = { action: { kind, id: item.id }, quote: item.text, change: item.kind };
  }
}

function applyLocally(action: ReviewAction) {
  const current = review.value;
  if (!current) return;
  if (action.kind === "resolve" || action.kind === "reopen") {
    const resolved = action.kind === "resolve";
    review.value = {
      ...current,
      comments: current.comments.map((t) => (t.threadId === action.id ? { ...t, resolved } : t)),
    };
  } else if (action.kind === "reply") {
    review.value = {
      ...current,
      comments: current.comments.map((t) =>
        t.threadId === action.id
          ? {
              ...t,
              messages: [
                ...t.messages,
                { id: `local-${Date.now()}`, content: action.body, user: { name: "You", first_name: null, last_name: null } },
              ],
            }
          : t,
      ),
    };
  } else if (action.kind === "accept" || action.kind === "reject") {
    review.value = {
      ...current,
      changes: current.changes.filter((c) => c.id !== action.id),
    };
  }
  if (review.value) saveSnapshot(review.value, false);
}

function submitted(action: ReviewAction) {
  if (action.kind === "add") tab.value = "Open";
  pending.value = undefined;
  applyLocally(action);
  notify("Updated on Overleaf", "success");
  void refresh();
}

async function copyReport() {
  if (error.value?.kind !== "invalidResponse") return;
  try {
    await navigator.clipboard.writeText(diagnostic(error.value));
    notify("Diagnostic report copied", "success");
  } catch {
    notify("Could not copy the report", "error");
  }
}

async function jump(item: ReviewItem) {
  active.value = "";
  const path = item.path;
  const node = findNode(path);
  if (!node || node.isDir || fileKind(path) !== "text") {
    missing.value.add(itemKey(item));
    notify("This file isn’t available in the local project.");
    return;
  }
  if (state.openPath !== path) {
    await flushSave();
    if (closed || state.conflict || state.saveState !== "saved") return;
    await openFile(path);
  }
  if (closed || state.openPath !== path) return;
  syncContentFromEditor();
  const target = reviewTarget(item, state.content, cached.value);
  if (!target) {
    missing.value.add(itemKey(item));
    notify("Couldn’t match this passage in the local copy. The text may have changed.");
    return;
  }
  for (const dir of ancestors(path)) state.expanded[dir] = true;
  showSource();
  missing.value.delete(itemKey(item));
  active.value = itemKey(item);
  if (compact) {
    list.value = false;
    page.value = items.value.findIndex(row => itemKey(row) === active.value);
  }
  await nextTick();
  editorBridge.goto?.(target.line, target.column, target.length);
  editorBridge.focus?.();
}
</script>

<template>
  <Panel title="Overleaf review" class="text-[13px]"
    :class="{ 'w-[clamp(300px,26vw,410px)] shrink-0 border-r border-divider bg-toolbar text-surface-fg': !compact }">
    <template #controls>
    <div v-if="compact" class="flex min-w-0 flex-1 items-center gap-1">
      <template v-if="!list && items.length">
        <button class="tool" title="Previous thread" :disabled="!page" @click="step(-1)"><Icon name="chevron_left" :size="16" /></button>
        <span class="text-xs tabular-nums">{{ page + 1 }} of {{ items.length }}</span>
        <button class="tool" title="Next thread" :disabled="page + 1 >= items.length" @click="step(1)"><Icon name="chevron_right" :size="16" /></button>
      </template>
      <span v-if="list || tab !== 'Open' || !items.length" class="pl-2 text-xs">{{ tab }}</span>
      <span class="flex-1" />
      <button class="tool" title="Comment on selection" :disabled="!canDraft" @click="newComment"><Icon name="add_comment" :size="17" /></button>
      <Dropdown label="Review actions" :width="214">
        <template #trigger="{ toggle }">
          <button class="tool" title="Review actions" @click="toggle"><Icon name="more_horiz" :size="18" /></button>
        </template>
        <MenuItem @select="list = !list">{{ list ? 'One at a time' : 'Show all' }}</MenuItem>
        <MenuItem v-for="name in tabs" :key="name" :checked="name === tab" @select="selectGroup(name)">
          {{ name }} · {{ groups[name].length }}
        </MenuItem>
        <div class="menu-gap" />
        <MenuItem icon="refresh" :disabled="busy || paused" @select="refresh()">Refresh reviews</MenuItem>
      </Dropdown>
    </div>
    <header v-else class="flex h-9 shrink-0 items-center gap-1 border-b border-divider px-3">
      <h2 class="flex-1 font-semibold">Overleaf review</h2>
      <button class="tool" title="Refresh reviews" aria-label="Refresh reviews" :disabled="busy || paused" @click="refresh()">
        <Icon name="refresh" :size="18" :class="{ 'animate-spin': busy }" />
      </button>
      <button class="tool" title="Close review" aria-label="Close review" @click="closeTool('review')">
        <Icon name="close" :size="18" />
      </button>
    </header>
    <div v-if="error" role="alert" :class="compact ? 'mb-3 rounded-xl bg-warning-light p-3' : 'border-b border-divider bg-warning-light p-3'">
      {{ problem }}
      <button v-if="error.kind === 'signInRequired'" class="rounded-lg bg-sidebar-hover px-2 py-1 font-semibold text-accent" :disabled="busy" @click="refresh(true)">Sign in</button>
      <button v-if="error.kind === 'invalidResponse'" class="block font-semibold underline" @click="copyReport">Copy diagnostic report</button>
    </div>
    <p v-if="review && cached" role="status" class="text-surface-muted" :class="compact ? 'mb-3 px-1' : 'border-b border-divider p-3'">
      {{ paused ? "Local only" : "Read-only" }} · Last refreshed {{ new Date(review.refreshed).toLocaleString() }}
    </p>
    <p v-if="review?.cacheFailed" role="alert" class="p-3 text-danger">Couldn’t save this review for offline use.</p>
    <button v-if="review && !compact" class="mx-3 my-2 flex items-center justify-center gap-2 rounded-full bg-accent py-1.5 font-semibold text-white hover:bg-accent-hover disabled:opacity-50" :disabled="!canDraft" @click="newComment">
      <Icon name="add_comment" :size="16" /> Comment on selection
    </button>
    <div v-if="review && !compact" class="flex shrink-0 border-b border-divider bg-surface">
      <button
        v-for="name in tabs"
        :key="name"
        class="flex-1 border-b-2 py-2.5 text-[12px] hover:bg-surface-hover"
        :class="name === tab ? 'border-accent font-semibold' : 'border-transparent text-surface-muted'"
        :aria-pressed="name === tab"
        @click="tab = name"
      >
        {{ name }} <span class="ml-0.5 tabular-nums">{{ groups[name].length }}</span>
      </button>
    </div>
    </template>
    <div v-if="review" :key="compact && !list ? tab + page : tab" class="space-y-3" :class="compact ? 'p-1' : 'p-3'">
      <p v-if="!groups[tab].length" class="py-5 text-center text-surface-muted">
        {{ tab === "Changes" ? "No tracked changes." : `No ${tab.toLowerCase()} comments.` }}
      </p>
      <article
        v-for="item in visible"
        :key="itemKey(item)"
        class="[overflow-wrap:anywhere]"
        :class="compact ? 'leading-relaxed' : ['rounded-lg border bg-surface p-3', active === itemKey(item) ? 'border-accent' : 'border-surface-border']"
      >
        <button class="block w-full text-left" title="Go to passage" @click="jump(item)">
          <span class="flex items-center gap-1 text-[12px] text-surface-muted hover:underline">
            <Icon name="description" :size="15" />
            <span class="truncate">{{ item.path }}</span>
            <span v-if="unplaced.has(itemKey(item))" class="shrink-0">· Unplaced</span>
            <span v-else class="shrink-0">· Line {{ item.line }}</span>
            <Icon name="arrow_forward" :size="16" class="ml-auto" />
          </span>
          <template v-if="'messages' in item">
            <span v-if="!compact || list || unplaced.has(itemKey(item))" class="mt-2 block font-mono text-[12px] text-surface-muted whitespace-pre-wrap">{{ item.selectedText || "Selection unavailable" }}</span>
            <span v-for="message in item.messages" :key="message.id" class="mt-3 block">
              <span class="block font-semibold">{{ authorName(message.user) }}</span>
              <span class="whitespace-pre-wrap">{{ message.content }}</span>
            </span>
          </template>
          <template v-else>
            <span class="mt-2 block font-semibold">{{ authorName(item.author) }} · {{ item.kind === "insert" ? "Insertion" : "Deletion" }}</span>
            <span
              class="mt-1 block rounded px-2 py-1 font-mono text-[12px] whitespace-pre-wrap"
              :class="item.kind === 'insert' ? 'bg-accent-light' : 'bg-danger-light line-through'"
            >{{ item.text }}</span>
          </template>
        </button>
        <details v-if="item.context && (!compact || unplaced.has(itemKey(item)))" class="mt-2 text-[12px] text-surface-muted">
          <summary class="cursor-pointer hover:underline">Show context</summary>
          <div class="mt-2 font-mono whitespace-pre-wrap">
            <div>{{ item.context.before.join("\n") }}</div>
            <strong class="block text-surface-fg">{{ item.context.line }}</strong>
            <div>{{ item.context.after.join("\n") }}</div>
          </div>
        </details>
        <div class="mt-3 flex gap-2 pt-2" :class="compact ? 'justify-between text-accent' : 'border-t border-surface-border'">
          <template v-if="'threadId' in item">
            <button v-if="!item.resolved" class="action" :disabled="!canDraft" @click="respond(item, 'reply')">{{ state.reviewDrafts.has(draftKey(review.projectId, { kind: 'reply', id: item.threadId, body: '' })) ? 'Resume reply' : 'Reply' }}</button>
            <button class="action" :disabled="!canAct" @click="respond(item, item.resolved ? 'reopen' : 'resolve')">
              {{ item.resolved ? "Reopen" : "Resolve" }}
            </button>
          </template>
          <template v-else>
            <button class="action" :disabled="!canAct" @click="respond(item, 'accept')">Accept</button>
            <button class="action" :disabled="!canAct" @click="respond(item, 'reject')">Reject</button>
          </template>
        </div>
      </article>
    </div>
    <p v-else-if="busy" role="status" class="p-5 text-center text-surface-muted">Loading review…</p>
    <p v-else-if="paused" role="status" class="p-5 text-center text-surface-muted">No saved review. Reviews load after incognito editing ends.</p>
    <ReviewDialog
      v-if="pending && review"
      :key="draftKey(review.projectId, pending.action)"
      v-bind="pending"
      :project-id="review.projectId"
      @close="pending = undefined"
      @submitted="submitted"
    />
  </Panel>
</template>

<style scoped>
@reference "../style.css";
.action {
  @apply rounded px-2 py-1 text-[12px] font-semibold hover:bg-surface-hover disabled:opacity-50;
}
.tool:disabled { opacity:.35; }
.tool {
  @apply flex h-7 w-7 items-center justify-center rounded text-toolbar-fg hover:bg-header-hover;
}
</style>
