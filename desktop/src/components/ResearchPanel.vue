<script setup lang="ts">
// Ask: a read-only conversation with the chosen AI tool. Nothing is sent without a click, and nothing
// here writes to the manuscript.
import { computed, nextTick, onMounted, ref, watch } from "vue";
import {
  chat, include, newConversation, refresh, research, send, startsNew, stop, touch,
  type Excerpt, type Row, type Target,
} from "../lib/chat";
import { closeTool, openSettings } from "../lib/desk";
import { useHost } from "../lib/host";
import { errorMessage } from "../lib/ipc";
import { closePopover } from "../lib/overlay";
import { choiceProblem, loadProviders, PROVIDERS, providers, type Choice } from "../lib/providers";
import { settings } from "../lib/settings";
import { flushSave, gotoLocation, state } from "../lib/store";
import Answer from "./Answer.vue";
import AskSources from "./AskSources.vue";
import Icon from "./Icon.vue";
import Panel from "./Panel.vue";
import ProviderPicker from "./ProviderPicker.vue";

const compact = useHost().kind === "panel";
const panel = ref<InstanceType<typeof Panel>>();
const composer = ref<HTMLElement>();
const field = ref<HTMLTextAreaElement>();
const step = ref<InstanceType<typeof AskSources>>();

const choice = computed(() => settings.aiChoice.research);
const provider = computed(() => PROVIDERS[choice.value.provider]);
const problem = computed(() => providers.list ? choiceProblem(providers.list, choice.value, "research") : "");
const signedOut = computed(() => {
  const info = providers.list?.find(p => p.provider === choice.value.provider);
  return !!info?.installed && !info.signedIn;
});
const busy = computed(() => chat.running || chat.preparing);
const ready = computed(() => !!providers.list && !problem.value && !!chat.shown && !!chat.question.trim());
const sources = computed(() => {
  const shown = chat.shown;
  const n = (shown?.sections.length ?? 0) + (shown?.folders.length ?? 0) + chat.attachments.length;
  return { count: n, label: n ? `${n} ${n === 1 ? "source" : "sources"}` : "No sources", names: [
    ...shown?.sections.map(s => s.title) ?? [], ...shown?.folders.map(f => f.name) ?? [],
    ...chat.attachments.map(a => a.label),
  ].join(", ") };
});

/** The open file, while it is the obvious thing to ask about and nothing is chosen. */
const offer = computed(() => {
  const path = state.openPath;
  const empty = !chat.turns.length && !!chat.shown && !sources.value.count;
  return empty && path && chat.files.includes(path) ? path : null;
});

async function save() {
  await flushSave();
  if (state.saveState === "error" || state.conflict) throw new Error("Save your changes first.");
}

function share(path: string) {
  include(path, save).catch(error => { chat.error = errorMessage(error); });
  field.value?.focus();
}

function submit(again?: string) {
  if (providers.list && !problem.value) void send(choice.value, save, again);
}

/** A double click that sends must not then stop what it sent. */
function press(event: MouseEvent) {
  if (!busy.value) submit();
  else if (event.detail < 2) stop();
}

function keys(event: KeyboardEvent) {
  if (event.key !== "Enter" || !(event.metaKey || event.ctrlKey)) return;
  // The window's handler would recompile.
  event.preventDefault();
  event.stopPropagation();
  if (!event.repeat) submit();
}

/** After an error: the sources could not be read, or the message did not go. */
function retry() {
  chat.error = "";
  if (chat.shown) submit();
  else void refresh();
}

function choose(picked: Choice) {
  settings.aiChoice.research = picked;
}

// --- The conversation -------------------------------------------------------

/** The cited lines being shown, under the answer that cited them. */
const quoted = ref<{ key: string; excerpt: Excerpt }>();

function open(target: Target | null, key: string) {
  if (!target) return;
  if (target.kind === "source") return void gotoLocation(target.path, target.line);
  if (quoted.value?.key === key) return void (quoted.value = undefined);
  research.excerpt(target.folder, target.path, target.from, Math.min(target.to, target.from + 399))
    .then(excerpt => { quoted.value = { key, excerpt }; })
    .catch(error => { chat.error = errorMessage(error); });
}

type Read = Extract<Row, { kind: "read" }>;
const reads = (rows: Row[]) => rows.filter((row): row is Read => row.kind === "read");
const summary = (rows: Read[]) => {
  const refused = rows.filter(r => r.refused).length;
  return `Read ${rows.length} ${rows.length === 1 ? "item" : "items"}${refused ? ` · ${refused} refused` : ""}`;
};

// --- Layout -----------------------------------------------------------------

function grow() {
  const box = field.value;
  if (!box) return;
  box.style.height = "0";
  // Eight lines, then it scrolls.
  box.style.height = `${Math.min(box.scrollHeight, 182)}px`;
}

const scroller = () => panel.value?.scroller;
const atEnd = (box: HTMLElement) => box.scrollHeight - box.scrollTop - box.clientHeight < 80;
async function toEnd() {
  await nextTick();
  const box = scroller();
  if (box) box.scrollTop = box.scrollHeight;
}

// The conversation runs under the composer, and leaves room for as much of it as there is.
watch(composer, (element, _, onCleanup) => {
  const pinned = element?.closest<HTMLElement>(".panel-pinned");
  const box = scroller();
  if (!pinned || !box) return;
  const observer = new ResizeObserver(() => {
    const follow = atEnd(box);
    box.style.setProperty("--composer", `${pinned.offsetHeight}px`);
    if (follow) box.scrollTop = box.scrollHeight;
  });
  observer.observe(pinned);
  onCleanup(() => {
    observer.disconnect();
    box.style.removeProperty("--composer");
  });
}, { flush: "post" });

watch(() => chat.question, grow, { flush: "post" });
watch(field, grow, { flush: "post" });
watch(() => chat.turns[0], () => { quoted.value = undefined; });
// A new question comes into view, and the answer is followed unless the author has scrolled back.
watch(() => chat.turns.length, toEnd);
watch(() => chat.turns, () => {
  const box = scroller();
  if (box && atEnd(box)) void toEnd();
}, { deep: true });

watch(choice, touch);
watch(() => JSON.stringify([chat.sections, chat.folders, chat.attachments]), () => void refresh());
// With the Sources step open, its text follows the paper. Otherwise the field's focus and the click are enough.
watch(() => state.saveState, saved => { if (saved === "saved" && chat.choosing) void refresh(); });

onMounted(() => {
  void loadProviders();
  void refresh();
  // Panel has put back where the reader was; otherwise the newest is what matters.
  if (!chat.choosing && !scroller()?.scrollTop) void toEnd();
});
</script>

<template>
  <Panel ref="panel" title="Ask" :back="chat.choosing ? 'Sources' : undefined" @back="chat.choosing = false"
    :class="compact ? 'flex min-h-full flex-col' : 'w-[clamp(300px,26vw,410px)] shrink-0 border-r border-divider bg-toolbar text-surface-fg'">
    <template v-if="!compact || chat.choosing" #controls>
      <button v-if="compact" class="all ml-auto" title="All manuscript sections" @click="step?.toggleAll()">
        {{ step?.all ? "Clear" : "Select all" }}
      </button>
      <header v-else class="flex h-9 shrink-0 items-center gap-2 border-b border-divider px-3 text-[13px]">
        <button v-if="chat.choosing" class="panel-back" @click="chat.choosing = false">
          <Icon name="chevron_left" :size="19" />Sources
        </button>
        <h2 v-else class="font-semibold">Ask</h2>
        <button v-if="chat.choosing" class="all ml-auto" title="All manuscript sections" @click="step?.toggleAll()">
          {{ step?.all ? "Clear" : "Select all" }}
        </button>
        <button :class="{ 'ml-auto': !chat.choosing }" title="Close Ask" aria-label="Close Ask" @click="closeTool('ask')">
          <Icon name="close" :size="18" />
        </button>
      </header>
    </template>

    <AskSources v-if="chat.choosing" ref="step" :class="{ 'p-3': !compact }" />

    <div v-else class="flex min-h-full flex-1 flex-col justify-end px-2.5 pt-1.5 text-[13.5px] leading-[1.55] [overflow-wrap:anywhere]">
      <section v-for="(turn, t) in chat.turns" :key="t" class="mt-7 first:mt-0">
        <p class="font-semibold whitespace-pre-wrap">{{ turn.question }}</p>
        <template v-for="(row, r) in turn.rows" :key="r">
          <Answer v-if="row.kind === 'text'" class="mt-3" :segments="row.segments ?? [{ text: row.text, cite: null }]"
            :provider="provider.name" @open="(target, at) => open(target, `${t}:${r}:${at}`)" />
        </template>
        <details v-if="turn.done && reads(turn.rows).length" class="mt-2 text-[12px] text-surface-muted">
          <summary class="cursor-pointer">{{ summary(reads(turn.rows)) }}</summary>
          <button v-for="(row, r) in reads(turn.rows)" :key="r" class="mt-1 block w-full text-left enabled:hover:underline"
            :disabled="!row.target" @click="open(row.target, `${t}:read:${r}`)">
            {{ row.label }}<span v-if="row.refused" class="text-danger"> · refused</span>
          </button>
        </details>
        <pre v-if="quoted?.key.startsWith(`${t}:`)" tabindex="0" aria-label="Excerpt" class="excerpt">{{
          `${quoted.excerpt.path}:${quoted.excerpt.from}-${quoted.excerpt.to}\n${quoted.excerpt.lines.join("\n")}` }}</pre>
        <p v-if="!turn.done" role="status" class="mt-3 text-[12.5px] text-surface-muted">
          {{ reads(turn.rows).at(-1)?.label ?? `${provider.name} is answering…` }}
        </p>
        <p v-if="turn.failed" role="alert" class="mt-3" :class="turn.failed === 'Stopped.' ? 'text-surface-muted' : 'text-danger'">
          {{ turn.failed }}
        </p>
        <button v-if="turn.failed && t === chat.turns.length - 1 && !busy" class="action" @click="submit(turn.question)">
          Try again
        </button>
      </section>
      <button v-if="chat.turns.length" class="mt-3 flex items-center gap-1 self-start text-[12.5px] text-surface-muted hover:underline"
        @click="newConversation(); field?.focus()">
        <Icon name="add" :size="15" />New chat
      </button>
    </div>

    <template v-if="!chat.choosing" #pinned>
      <!-- The model list opens above all of it, and hands the focus back to its button. -->
      <div ref="composer" class="ask-composer" tabindex="-1" :class="{ 'px-3 pb-3': !compact }"
        @focus.self="composer?.querySelector<HTMLElement>('[aria-haspopup=menu]')?.focus()">
        <div class="flex flex-col gap-2 text-[12.5px] leading-snug">
          <div v-if="!chat.turns.length && (!chat.question || offer)" class="px-1 pb-1.5">
            <template v-if="!chat.question">
              <p class="text-[19px] leading-[1.3] font-[550] tracking-[-.02em]">Ask about your paper or code</p>
              <p class="mt-1 text-surface-muted">Answers can’t edit your files.</p>
            </template>
            <button v-if="offer" class="include" :title="`Share all sections of ${offer}`" @click="share(offer)">
              <Icon name="add" :size="16" /><span class="truncate">Include {{ offer.split("/").at(-1) }}</span>
            </button>
          </div>
          <p v-if="providers.error" role="alert" class="px-1 text-danger">
            {{ providers.error }} <button class="action" @click="loadProviders(true)">Try again</button>
          </p>
          <button v-if="signedOut" class="action self-start px-1" @click="openSettings('ai')">
            Sign in to {{ provider.name }}<Icon name="chevron_right" :size="15" />
          </button>
          <p v-else-if="problem" role="alert" class="px-1 text-danger">
            {{ problem }} <button class="action" @click="openSettings('ai')">Open Settings</button>
          </p>
          <p v-else-if="startsNew(choice)" role="status" class="px-1 text-surface-muted">
            Starts a new chat with {{ provider.name }}.
          </p>
          <p v-if="chat.changed" role="status" class="px-1">
            Sources changed. <button class="action" @click="chat.choosing = true; chat.changed = false">Check them</button>, then send again.
          </p>
          <p v-if="chat.error" role="alert" class="px-1 text-danger">
            {{ chat.error }} <button v-if="(ready || !chat.shown) && !busy" class="action" @click="retry">Try again</button>
          </p>
        </div>
        <div class="message">
          <textarea ref="field" v-model="chat.question" aria-label="Question" rows="1" maxlength="4000"
            :placeholder="chat.turns.length ? 'Ask a follow-up…' : 'Ask a question…'" @keydown="keys" @focus="closePopover(); refresh()" />
          <button type="button" class="go" :aria-label="busy ? 'Stop' : 'Send'" :title="busy ? 'Stop' : 'Send (⌘↩)'"
            :disabled="!busy && !ready" @click="press">
            <Icon :name="busy ? 'stop' : 'arrow_upward'" :size="20" :fill="busy" />
          </button>
        </div>
        <div class="ask-context">
          <button class="sources" :title="sources.names ? `Sources: ${sources.names}` : 'Sources'"
            :aria-label="`Sources · ${sources.label}`" @click="chat.choosing = true">
            <Icon name="attach_file" :size="15" />{{ sources.label }}
          </button>
          <ProviderPicker :choice="choice" place="research" :disabled="busy" :above="() => composer" @choose="choose" />
        </div>
      </div>
    </template>
  </Panel>
</template>

<style scoped>
.excerpt {
  flex:none; max-height:13rem; margin-top:8px; overflow:auto; white-space:pre-wrap; overflow-wrap:anywhere;
  border-radius:10px; padding:8px; background:var(--surface-hover); font:11.5px/1.5 Menlo, monospace;
}
.action { display:inline-flex; align-items:center; font-weight:600; color:var(--action-ink, var(--ol-green)); }
.action:hover { text-decoration:underline; }
.all { flex:none; border-radius:8px; padding:4px 6px; font-size:12.5px; color:var(--surface-muted); }
.all:hover { color:var(--surface-fg); }
.include {
  display:inline-flex; max-width:100%; align-items:center; gap:5px; height:32px; margin-top:10px; padding:0 13px 0 10px;
  border-radius:999px; background:var(--field); font-size:13px; font-weight:600; color:var(--action-ink, var(--ol-green));
}
.include:hover { background:var(--selected, var(--field)); }
.ask-composer { outline:none; container-type:inline-size; }
.message {
  display:flex; align-items:flex-end; gap:4px; margin-top:8px; padding:6px; border-radius:20px;
  background:var(--field);
}
.message:focus-within { outline:1.5px solid var(--focus); outline-offset:1px; }
/* The field is the rounded shape around it, not the textarea. */
.message textarea {
  flex:1; min-width:0; min-height:35px; max-height:182px; resize:none; overflow-y:auto;
  padding:7px 2px 7px 9px; border:0; border-radius:0; background:none; font-size:14px; line-height:21px;
}
.message textarea:focus-visible { outline:none; }
.go {
  display:grid; flex:none; place-items:center; width:31px; height:31px; margin:2px; border-radius:50%;
  background:var(--primary); color:var(--on-primary, #fff);
}
.go:hover:enabled { background:var(--primary-hover); }
.go:disabled { background:var(--disabled); color:var(--disabled-ink); }
.ask-context { display:flex; align-items:center; gap:9px; min-width:0; min-height:42px; margin-top:8px; padding-left:4px; }
.sources {
  display:inline-flex; flex:none; align-items:center; gap:3px; border-radius:8px; padding:4px 2px;
  font-size:12px; color:var(--surface-muted); white-space:nowrap;
}
.sources:hover { color:var(--surface-fg); }
.ask-context > :last-child { min-width:0; }
/* Narrow panels keep both names beside the corner button. */
@container (max-width:331px) {
  .sources .material-symbols-outlined { display:none; }
}
@container (max-width:287px) {
  .ask-context { gap:4px; padding-left:0; }
  .ask-context .sources, .ask-context :deep(.quiet-picker) { font-size:11.5px; gap:1px; }
}
</style>
