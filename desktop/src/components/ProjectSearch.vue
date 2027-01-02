<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { allFiles, editorBridge, openFile, replaceInProject, state, syncContentFromEditor } from "../lib/store";
import { useDraft } from "../lib/drafts";
import { decide } from "../lib/overlay";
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
const replacing = useDraft("search-replacing", () => false);
const replaceField = ref<HTMLInputElement>();
/** Files that `state.texts` doesn't hold, read from disk. */
const loaded = ref<Record<string, string>>({});
const skipped = ref(0);
const loading = ref(true);
const busy = ref(false);
const pending = ref(false);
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
  clearTimeout(timer);
  timer = setTimeout(scan, 150);
}

watch([query, matchCase, wholeWord, loading, () => paths.value.map(source)], schedule);
// A file just left, or one added since, has to be read again.
watch(() => [state.openPath, ...paths.value].join("\n"), () => void load());

const total = computed(() => results.value.reduce((sum, r) => sum + r.matches.length, 0));
const selected = computed(() =>
  results.value
    .map((r) => ({ path: r.path, text: r.text, matches: r.matches.filter((m) => !r.off.has(m.from)) }))
    .filter((r) => r.matches.length),
);
const count = computed(() => selected.value.reduce((sum, r) => sum + r.matches.length, 0));
const plural = (n: number, one: string, many = one + "s") => `${n} ${n === 1 ? one : many}`;
const ready = computed(() => !!count.value && !truncated.value && !pending.value && !loading.value && !busy.value);
const status = computed(() => {
  if (!query.value) return "Type to search all files.";
  if (total.value) return "";
  return loading.value || pending.value ? "Searching…" : "No matches";
});

function toggle(result: Result, match: Match) {
  const off = new Set(result.off);
  if (!off.delete(match.from)) off.add(match.from);
  results.value = results.value.map((r) => (r === result ? { ...r, off } : r));
}

async function show(path: string, match: Match) {
  if (busy.value) return;
  await openFile(path);
  if (state.openPath !== path) return;
  showSource();
  await nextTick();
  editorBridge.goto?.(match.line, match.column, match.to - match.from);
}

async function toggleReplace() {
  replacing.value = !replacing.value;
  await nextTick();
  replaceField.value?.focus();
}

/** The line around a match, marked where it was cut short. */
function parts({ preview, previewFrom, from, to, column }: Match) {
  const before = preview.slice(0, previewFrom);
  const end = previewFrom + to - from;
  const after = preview.slice(end);
  return [
    column - 1 > previewFrom ? "…" + before : before.trimStart(),
    preview.slice(previewFrom, end),
    // findMatches keeps at most 60 characters after a match.
    after.length === 60 ? after + "…" : after,
  ];
}

async function replace() {
  if (!ready.value) return;
  const edits = selected.value;
  const text = replacement.value;
  const matches = plural(count.value, "match", "matches");
  const where = plural(edits.length, "file");
  const ok = await decide({
    title: `Replace ${matches}?`,
    message: text ? `“${query.value}” becomes “${text}” in ${where}.` : `“${query.value}” is removed from ${where}.`,
    confirm: "Replace",
    still: () => selected.value === edits,
  });
  if (!ok) return;
  busy.value = true;
  try {
    await replaceInProject(edits, text);
  } finally {
    await load();
    busy.value = false;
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
      <div class="find">
        <input ref="field" v-model="query" type="search" autofocus aria-label="Find in project" placeholder="Search" />
        <button class="option" title="Match case" aria-label="Match case" :aria-pressed="matchCase" @click="matchCase = !matchCase">
          <Icon name="match_case" :size="17" />
        </button>
        <button class="option" title="Whole word" aria-label="Whole word" :aria-pressed="wholeWord" @click="wholeWord = !wholeWord">
          <Icon name="match_word" :size="17" />
        </button>
      </div>
      <button class="bar-tool" title="Replace" aria-label="Replace" :aria-pressed="replacing" @click="toggleReplace">
        <Icon name="edit" :size="18" />
      </button>
    </template>
    <div class="text-[13px]">
      <form v-if="replacing" class="mb-3" @submit.prevent="replace">
        <input ref="replaceField" v-model="replacement" class="w-full" aria-label="Replace with" placeholder="Replace with" />
        <div class="panel-actions !mt-2">
          <Btn type="submit" variant="primary" :disabled="!ready">Replace {{ plural(count, "match", "matches") }}</Btn>
        </div>
      </form>
      <p v-if="skipped" class="short-note">Skipped {{ plural(skipped, "unreadable file") }}.</p>
      <p v-if="truncated" class="short-note">Showing the first {{ LIMIT }} matches. Narrow the search to replace.</p>
      <section v-for="result in results" :key="result.path" :aria-label="result.path">
        <h3 class="group-label">{{ result.path }}</h3>
        <ul>
          <li v-for="match in result.matches" :key="match.from" class="hit" :class="{ off: replacing && result.off.has(match.from) }">
            <button type="button" class="go" @click="show(result.path, match)">
              <span class="line">{{ match.line }}</span>
              <span v-for="[before, found, after] in [parts(match)]" :key="0" class="text">{{ before }}<mark>{{ found }}</mark>{{ after }}</span>
            </button>
            <button v-if="replacing" type="button" class="bar-tool leave" :disabled="busy"
              :title="result.off.has(match.from) ? 'Include' : 'Leave out'"
              :aria-label="`${result.off.has(match.from) ? 'Include' : 'Leave out'} match on line ${match.line} of ${result.path}`"
              @click="toggle(result, match)">
              <Icon :name="result.off.has(match.from) ? 'undo' : 'close'" :size="16" />
            </button>
          </li>
        </ul>
      </section>
      <p v-if="status" class="short-note" role="status">{{ status }}</p>
    </div>
  </Panel>
</template>

<style scoped>
.find {
  display:flex; flex:1; min-width:0; height:30px; align-items:center; gap:1px; padding-right:3px;
  border:1px solid var(--panel-edge); border-radius:15px; background:var(--field);
}
.find:focus-within { outline:2px solid var(--focus); outline-offset:-2px; }
.find input { flex:1; min-width:0; height:100%; padding:0 4px 0 11px; border:0; background:none; outline:none; font-size:13px; }
.option { display:grid; flex:none; width:23px; height:23px; place-items:center; border-radius:50%; color:var(--muted-ink); }
.option:hover { background:var(--hover); }
.option[aria-pressed=true] { color:var(--action-ink); background:var(--selected); }
.hit { display:flex; align-items:flex-start; gap:2px; border-radius:12px; }
.hit:hover { background:var(--hover); }
.go { display:flex; flex:1; min-width:0; align-items:baseline; gap:10px; padding:7px 10px; border-radius:12px; text-align:left; }
.line { min-width:18px; flex:none; font-size:12px; font-variant-numeric:tabular-nums; color:var(--muted-ink); }
.text { display:-webkit-box; min-width:0; overflow:hidden; white-space:pre-wrap; overflow-wrap:anywhere; -webkit-box-orient:vertical; -webkit-line-clamp:3; }
.text mark { border-radius:3px; background:var(--mark); color:inherit; }
.off .text { text-decoration:line-through; opacity:.55; }
.leave { margin-top:3px; opacity:0; }
.hit:hover .leave, .hit:focus-within .leave, .off .leave { opacity:1; }
@media (hover: none) { .leave { opacity:1; } }
</style>
