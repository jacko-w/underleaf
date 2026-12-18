<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { overleaf, type OverleafError, type Review, type ReviewAction } from "../lib/overleaf";
import { authorName, diagnostic, reviewTarget, type ReviewItem } from "../lib/review";
import { ancestors, editorBridge, fileKind, findNode, flushSave, notify, openFile, state } from "../lib/store";
import ReviewDialog from "./ReviewDialog.vue";
import Icon from "./Icon.vue";

defineEmits<{ close: [] }>();

const review = ref<Review>();
const busy = ref(false);
const cached = ref(false);
const unplaced = ref(new Set<string>());
const error = ref<OverleafError>();
const active = ref("");
const pending = ref<{ action: ReviewAction; quote: string; change?: "insert" | "delete" }>();
const canAct = computed(() => !busy.value && !error.value && !cached.value && !!review.value);
const tabs = ["Open", "Resolved", "Changes"] as const;
const tab = ref<(typeof tabs)[number]>("Open");
const groups = computed(() => ({
  Open: review.value?.comments.filter((thread) => !thread.resolved) ?? [],
  Resolved: review.value?.comments.filter((thread) => thread.resolved) ?? [],
  Changes: review.value?.changes ?? [],
}));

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
    if (signIn) await overleaf.signIn();
    if (closed) return;
    review.value = await overleaf.review();
    cached.value = false;
    unplaced.value.clear();
    error.value = undefined;
  } catch (reason) {
    cached.value = !!review.value;
    error.value = reason as OverleafError;
  } finally {
    busy.value = false;
  }
}

function onFocus() {
  if (!pending.value && error.value?.kind !== "signInRequired") void refresh();
}

onMounted(() => {
  window.addEventListener("focus", onFocus);
  void refresh();
});
onBeforeUnmount(() => {
  closed = true;
  window.removeEventListener("focus", onFocus);
});

function newComment() {
  const selection = editorBridge.selection?.();
  if (state.ui.layout === "pdf" || state.openKind !== "text" || !state.openPath || !selection?.text.trim()) {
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

async function submitted() {
  if (pending.value?.action.kind === "add") tab.value = "Open";
  pending.value = undefined;
  notify("Updated on Overleaf", "success");
  await refresh();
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

function itemKey(item: ReviewItem) {
  return "threadId" in item ? item.threadId : item.id;
}

async function jump(item: ReviewItem) {
  active.value = "";
  const path = item.path;
  const node = findNode(path);
  if (!node || node.isDir || fileKind(path) !== "text") {
    unplaced.value.add(itemKey(item));
    notify("This file isn’t available in the local project.");
    return;
  }
  if (state.openPath !== path) {
    await flushSave();
    if (closed || state.conflict || state.saveState !== "saved") return;
    await openFile(path);
  }
  if (closed || state.openPath !== path) return;
  const target = reviewTarget(item, state.content, cached.value);
  if (!target) {
    unplaced.value.add(itemKey(item));
    notify("Couldn’t match this passage in the local copy. The text may have changed.");
    return;
  }
  for (const dir of ancestors(path)) state.expanded[dir] = true;
  if (state.ui.layout === "pdf") state.ui.layout = "split";
  unplaced.value.delete(itemKey(item));
  active.value = itemKey(item);
  await nextTick();
  editorBridge.goto?.(target.line, target.column, target.length);
  editorBridge.focus?.();
}
</script>

<template>
  <aside aria-label="Overleaf review" class="flex w-[clamp(300px,26vw,410px)] shrink-0 flex-col border-r border-divider bg-toolbar text-[13px] text-surface-fg">
    <header class="flex h-9 shrink-0 items-center gap-1 border-b border-divider px-3">
      <h2 class="flex-1 font-semibold">Overleaf review</h2>
      <button class="tool" title="Refresh reviews" aria-label="Refresh reviews" :disabled="busy" @click="refresh()">
        <Icon name="refresh" :size="18" :class="{ 'animate-spin': busy }" />
      </button>
      <button class="tool" title="Close review" aria-label="Close review" @click="$emit('close')">
        <Icon name="close" :size="18" />
      </button>
    </header>
    <div v-if="error" role="alert" class="border-b border-divider bg-warning-light p-3">
      {{ problem }}
      <button v-if="error.kind === 'signInRequired'" class="rounded-full bg-accent px-2 py-1 font-semibold text-white" :disabled="busy" @click="refresh(true)">Sign in</button>
      <button v-if="error.kind === 'invalidResponse'" class="block font-semibold underline" @click="copyReport">Copy diagnostic report</button>
    </div>
    <p v-if="review && cached" role="status" class="border-b border-divider p-3 text-surface-muted">
      Read-only · Last refreshed {{ new Date(review.refreshed).toLocaleString() }}
    </p>
    <p v-if="review?.cacheFailed" role="alert" class="p-3 text-danger">Couldn’t save this review for offline use.</p>
    <button v-if="review" class="mx-3 my-2 flex items-center justify-center gap-2 rounded-full bg-accent py-1.5 font-semibold text-white hover:bg-accent-hover disabled:opacity-50" :disabled="!canAct" @click="newComment">
      <Icon name="add_comment" :size="16" /> Comment on selection
    </button>
    <div v-if="review" class="flex shrink-0 border-b border-divider bg-surface">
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
    <div v-if="review" :key="tab" class="min-h-0 flex-1 space-y-3 overflow-auto p-3">
      <p v-if="!groups[tab].length" class="py-5 text-center text-surface-muted">
        {{ tab === "Changes" ? "No tracked changes." : `No ${tab.toLowerCase()} comments.` }}
      </p>
      <article
        v-for="item in groups[tab]"
        :key="itemKey(item)"
        class="rounded-lg border bg-surface p-3 [overflow-wrap:anywhere]"
        :class="active === itemKey(item) ? 'border-accent' : 'border-surface-border'"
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
            <span class="mt-2 block border-l-2 border-accent pl-2 font-mono text-[12px] whitespace-pre-wrap">{{ item.selectedText || "Selection unavailable" }}</span>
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
        <details v-if="item.context" class="mt-2 text-[12px] text-surface-muted">
          <summary class="cursor-pointer hover:underline">Show context</summary>
          <div class="mt-2 font-mono whitespace-pre-wrap">
            <div>{{ item.context.before.join("\n") }}</div>
            <strong class="block text-surface-fg">{{ item.context.line }}</strong>
            <div>{{ item.context.after.join("\n") }}</div>
          </div>
        </details>
        <div class="mt-3 flex gap-2 border-t border-surface-border pt-2">
          <template v-if="'threadId' in item">
            <button v-if="!item.resolved" class="action" :disabled="!canAct" @click="respond(item, 'reply')">Reply</button>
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
    <ReviewDialog
      v-if="pending && review"
      v-bind="pending"
      :project-id="review.projectId"
      @close="pending = undefined"
      @submitted="submitted"
    />
  </aside>
</template>

<style scoped>
@reference "../style.css";
.action {
  @apply rounded px-2 py-1 text-[12px] font-semibold hover:bg-surface-hover disabled:opacity-50;
}
.tool {
  @apply flex h-7 w-7 items-center justify-center rounded text-toolbar-fg hover:bg-header-hover;
}
</style>
