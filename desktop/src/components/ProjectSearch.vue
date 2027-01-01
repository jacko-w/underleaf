<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { allFiles, editorBridge, openFile, replaceInProject, state, syncContentFromEditor } from "../lib/store";
import { useDraft } from "../lib/drafts";
import { showSource } from "../lib/desk";
import { ipc } from "../lib/ipc";
import { normalizeNewlines } from "../lib/editorSessions";
import { findMatches, searchable, type Match } from "../lib/projectSearch";
import Btn from "./Btn.vue";
import Icon from "./Icon.vue";
import Panel from "./Panel.vue";

const LIMIT = 1000;

interface Result {
  path: string;
  text: string;
  matches: Match[];
  /** Unchecked matches, by their offset. */
  off: Set<number>;
}

const field = ref<HTMLInputElement>();
const query = useDraft("search", () => "");
const matchCase = useDraft("search-case", () => false);
const wholeWord = useDraft("search-word", () => false);
const replacement = useDraft("search-replacement", () => "");
/** Files that `state.texts` doesn't hold, read from disk. */
const loaded = ref<Record<string, string>>({});
const skipped = ref(0);
const loading = ref(true);
const busy = ref(false);
const pending = ref(false);
const confirming = ref(false);
const truncated = ref(false);
const results = shallowRef<Result[]>([]);
let lastSearch = "";
let timer: ReturnType<typeof setTimeout> | undefined;

const paths = computed(() => allFiles(state.tree).filter(searchable));

let loads = 0;
async function load() {
  const token = ++loads;
  loading.value = true;
  const next: Record<string, string> = {};
  let failed = 0;
  await Promise.all(paths.value.map(async (path) => {
    if (state.texts[path] !== undefined) return;
    try {
      next[path] = await ipc.readFile(path);
    } catch {
      failed++;
    }
  }));
  if (token !== loads) return;
  loaded.value = next;
  skipped.value = failed;
  loading.value = false;
}

/** The text a replacement would be checked against. */
function source(path: string): string | undefined {
  if (path === state.openPath && state.openKind === "text") return normalizeNewlines(state.content);
  return state.texts[path] ?? loaded.value[path];
}

function scan() {
  const search = JSON.stringify([query.value, matchCase.value, wholeWord.value]);
  const before = new Map(search === lastSearch ? results.value.map((r) => [r.path, r]) : []);
  lastSearch = search;
  const next: Result[] = [];
  let count = 0;
  truncated.value = false;
  for (const path of paths.value) {
    const text = source(path);
    if (text === undefined) continue;
    let matches = findMatches(text, query.value, { matchCase: matchCase.value, wholeWord: wholeWord.value });
    if (matches.length > LIMIT - count) {
      truncated.value = true;
      matches = matches.slice(0, LIMIT - count);
    }
    if (!matches.length) continue;
    count += matches.length;
    const old = before.get(path);
    // Offsets move when a file changes: rather than guess which matches were unchecked, uncheck them all.
    const off = !old?.off.size ? new Set<number>() : old.text === text ? old.off : new Set(matches.map((m) => m.from));
    next.push({ path, text, matches, off });
  }
  results.value = next;
  pending.value = false;
}

function schedule() {
  pending.value = true;
  confirming.value = false;
  clearTimeout(timer);
  timer = setTimeout(scan, 150);
}

watch([query, matchCase, wholeWord, loading, () => paths.value.map(source)], schedule);
// A file just left, or one added since, has to be read again.
watch(() => [state.openPath, ...paths.value].join("\n"), () => void load());
watch(replacement, () => (confirming.value = false));

const total = computed(() => results.value.reduce((sum, r) => sum + r.matches.length, 0));
const selected = computed(() =>
  results.value
    .map((r) => ({ path: r.path, text: r.text, matches: r.matches.filter((m) => !r.off.has(m.from)) }))
    .filter((r) => r.matches.length),
);
const count = computed(() => selected.value.reduce((sum, r) => sum + r.matches.length, 0));

function toggle(result: Result, match: Match) {
  const off = new Set(result.off);
  if (!off.delete(match.from)) off.add(match.from);
  results.value = results.value.map((r) => (r === result ? { ...r, off } : r));
  confirming.value = false;
}

async function show(path: string, match: Match) {
  if (busy.value) return;
  await openFile(path);
  if (state.openPath !== path) return;
  showSource();
  await nextTick();
  editorBridge.goto?.(match.line, match.column, match.to - match.from);
}

async function replace(e: MouseEvent) {
  if (e.detail > 1) return; // a double click must not confirm
  if (!confirming.value) {
    confirming.value = true;
    return;
  }
  busy.value = true;
  try {
    await replaceInProject(selected.value, replacement.value);
  } finally {
    await load();
    busy.value = false;
    confirming.value = false;
  }
}

onMounted(async () => {
  syncContentFromEditor();
  await nextTick();
  field.value?.select();
  await load();
});
onBeforeUnmount(() => clearTimeout(timer));
</script>

<template>
  <Panel title="Find in project" width="36rem">
    <template #controls>
      <label class="search"><Icon name="search" :size="17" />
        <input ref="field" v-model="query" type="search" autofocus aria-label="Find in project" placeholder="Search" />
      </label>
    </template>
    <div class="flex flex-col gap-2 text-[13px]">
      <div class="flex gap-4 px-1">
        <label class="flex items-center gap-1.5"><input v-model="matchCase" type="checkbox" /> Match case</label>
        <label class="flex items-center gap-1.5"><input v-model="wholeWord" type="checkbox" /> Whole word</label>
      </div>
      <input v-model="replacement" aria-label="Replace with" placeholder="Replace with" />
      <p v-if="skipped" class="text-surface-muted">Skipped {{ skipped }} unreadable {{ skipped === 1 ? "file" : "files" }}.</p>
      <p v-if="truncated" class="text-surface-muted">Showing the first {{ LIMIT }} matches. Narrow the search to replace.</p>
      <div>
        <section v-for="result in results" :key="result.path" class="mb-2">
          <h3 class="break-all font-semibold">{{ result.path }}</h3>
          <div v-for="match in result.matches" :key="match.from" class="flex items-start gap-2 rounded-lg px-1 hover:bg-sidebar-hover">
            <input type="checkbox" class="mt-1" :checked="!result.off.has(match.from)" :disabled="busy"
              :aria-label="`Replace match on line ${match.line} of ${result.path}`" @change="toggle(result, match)" />
            <button type="button" class="min-w-0 flex-1 truncate py-0.5 text-left font-mono text-[12px]" @click="show(result.path, match)">
              <span class="mr-2 text-surface-muted">{{ match.line }}</span>
              <span class="whitespace-pre">{{ match.preview.slice(0, match.previewFrom) }}</span><mark
                class="rounded bg-accent/30 text-inherit whitespace-pre">{{ match.preview.slice(match.previewFrom, match.previewFrom + match.to - match.from) }}</mark><span
                class="whitespace-pre">{{ match.preview.slice(match.previewFrom + match.to - match.from) }}</span>
            </button>
          </div>
        </section>
        <p v-if="query && !loading && !pending && !total" class="text-surface-muted">No matches</p>
      </div>
    </div>
    <template #actions>
      <Btn variant="primary" :disabled="!count || truncated || pending || loading || busy" @click="replace">
        {{ confirming ? "Confirm replace" : `Replace ${count} in ${selected.length} ${selected.length === 1 ? "file" : "files"}` }}
      </Btn>
    </template>
  </Panel>
</template>

<style scoped>
.search { position:relative; flex:1; min-width:0; }
.search :deep(.material-symbols-outlined) { position:absolute; left:10px; top:50%; translate:0 -50%; color:var(--surface-muted); }
.search input { width:100%; padding-left:32px; }
</style>
