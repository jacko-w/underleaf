<script setup lang="ts">
// One thread or change. Selected, it opens in place: where it is, its replies, and what can be done.
import { computed, nextTick, ref, watch } from "vue";
import { authorHue, authorName, draftKey, fullTime, initials, shortTime, type ReviewItem } from "../lib/review";
import { canAct, canDraft, isLocal } from "../lib/reviews";
import { state } from "../lib/state";
import Btn from "./Btn.vue";
import Icon from "./Icon.vue";
import ReviewField from "./ReviewField.vue";

const props = defineProps<{ item: ReviewItem; project: string; selected: boolean; unplaced: boolean }>();
const emit = defineEmits<{ choose: []; ask: [kind: "reply" | "resolve" | "reopen" | "accept" | "reject", draft?: string] }>();

const thread = computed(() => "threadId" in props.item ? props.item : null);
const change = computed(() => "threadId" in props.item ? null : props.item);
const first = computed(() => thread.value?.messages[0]);
const replies = computed(() => thread.value?.messages.slice(1) ?? []);
const author = computed(() => authorName(change.value?.author ?? first.value?.user ?? null));
const time = computed(() => change.value?.timestamp ?? first.value?.timestamp);
const quote = computed(() => thread.value?.selectedText.trim());

const draft = computed(() => draftKey(props.project, { kind: "reply", id: thread.value?.threadId ?? "", body: "" }));
const drafted = computed(() => state.reviewDrafts.has(draft.value));
const busy = computed(() => isLocal(props.item));

const context = ref(false);
const replying = ref(false);
const field = ref<InstanceType<typeof ReviewField>>();
const replyButton = ref<HTMLButtonElement>();
watch(() => props.selected, on => {
  replying.value = false;
  // Without a place in the text, its surroundings are all there is to go by.
  context.value = on && props.unplaced;
}, { immediate: true });
// Sending takes the draft away, and the field with it.
watch(drafted, (now, before) => { if (before && !now && replies.value.at(-1)?.id.startsWith("local-")) replying.value = false; });

async function reply() {
  replying.value = true;
  await nextTick();
  field.value?.focus();
  (field.value?.$el as HTMLElement | undefined)?.scrollIntoView({ block: "nearest" });
}
async function leave() {
  replying.value = false;
  await nextTick();
  replyButton.value?.focus({ preventScroll: true });
}
const face = (name: string) => ({ "--h": authorHue(name) });
</script>

<template>
  <article class="review-tile" :class="{ selected, change }">
    <button type="button" class="jump" :aria-expanded="selected" @click="emit('choose')">
      <span class="who">
        <i class="face" :style="face(author)" aria-hidden="true">{{ initials(author) }}</i>
        <b>{{ author }}</b>
        <span class="when" :title="fullTime(time)">{{ shortTime(time) }}</span>
      </span>
      <template v-if="change">
        <span class="cite">{{ change.kind === "insert" ? "Insertion" : "Deletion" }}<template v-if="unplaced"> · Unplaced</template></span>
        <component :is="change.kind === 'insert' ? 'ins' : 'del'" class="said">{{ change.text }}</component>
      </template>
      <template v-else>
        <span v-if="unplaced" class="cite">Unplaced<template v-if="selected && quote"> · “{{ quote }}”</template></span>
        <span v-else-if="quote" class="cite placed">“{{ quote }}”</span>
        <span class="said">{{ first?.content }}</span>
      </template>
      <span v-if="!selected && (replies.length || drafted)" class="more">
        <template v-if="replies.length">{{ replies.length }} {{ replies.length === 1 ? "reply" : "replies" }}</template>
        <span v-if="drafted" class="draft">Draft</span>
      </span>
    </button>

    <template v-if="selected">
      <component :is="item.context ? 'button' : 'span'" class="where" :title="item.path" :aria-expanded="item.context ? context : undefined"
        @click="context = !context">
        <span class="truncate">{{ item.path.split("/").pop() }}</span><template v-if="!unplaced"> · {{ item.line }}</template>
        <Icon v-if="item.context" :name="context ? 'expand_more' : 'chevron_right'" :size="15" />
      </component>
      <p v-if="context && item.context" class="context">{{ [...item.context.before, ""].join("\n") }}<strong>{{ item.context.line }}</strong>{{ ["", ...item.context.after].join("\n") }}</p>

      <div v-for="message in replies" :key="message.id" class="reply">
        <span class="who">
          <i class="face" :style="face(authorName(message.user))" aria-hidden="true">{{ initials(authorName(message.user)) }}</i>
          <b>{{ authorName(message.user) }}</b>
          <span class="when" :title="fullTime(message.timestamp)">{{ shortTime(message.timestamp) }}</span>
        </span>
        <p>{{ message.content }}</p>
      </div>

      <template v-if="busy" />
      <div v-else-if="change || thread?.resolved" v-show="canAct" class="panel-actions">
        <template v-if="change">
          <Btn @click="emit('ask', 'reject')">Reject</Btn>
          <Btn variant="primary" @click="emit('ask', 'accept')">Accept</Btn>
        </template>
        <Btn v-else @click="emit('ask', 'reopen')">Reopen</Btn>
      </div>
      <ReviewField v-else-if="replying" ref="field" :draft="draft" :disabled="!canAct"
        :label="first?.user ? 'Reply to ' + author.split(' ')[0] : 'Reply'" @send="emit('ask', 'reply', draft)" @leave="leave" />
      <div v-else class="line">
        <button v-if="canDraft" ref="replyButton" type="button" class="action" @click="reply">{{ drafted ? "Resume reply" : "Reply" }}</button>
        <span v-else-if="drafted" class="draft">Draft kept</span>
        <button v-if="canAct" type="button" class="quiet" @click="emit('ask', 'resolve')">Resolve</button>
      </div>
    </template>
  </article>
</template>
