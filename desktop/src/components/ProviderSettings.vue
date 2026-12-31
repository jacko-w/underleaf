<script setup lang="ts">
// The author's own AI command-line tools: whether each can be used, and signing in and out.
// Checking them sends no prompt.
import { onMounted, ref } from "vue";
import { newConversation } from "../lib/chat";
import {
  cancelSignIn, loadProviders, providerPage, PROVIDERS, providers, signIn, signOut, type ProviderId,
} from "../lib/providers";
import Btn from "./Btn.vue";
import ConfirmModal from "./ConfirmModal.vue";
import SettingRow from "./SettingRow.vue";

const leaving = ref<ProviderId>();

async function leave() {
  const provider = leaving.value;
  leaving.value = undefined;
  if (!provider) return;
  // The conversation belongs to the account that is going.
  newConversation();
  await signOut(provider);
}

function enter(provider: ProviderId) {
  newConversation();
  void signIn(provider);
}

onMounted(() => void loadProviders());
</script>

<template>
  <div>
    <p v-if="providers.loading" role="status" class="py-3 text-[13px] text-surface-muted">Checking your AI tools…</p>
    <p v-if="providers.error" role="alert" class="py-2 text-[13px] text-danger">{{ providers.error }}</p>
    <p v-if="providers.signInError" role="alert" class="py-2 text-[13px] text-danger">{{ providers.signInError }}</p>

    <section v-for="info in providers.list" :key="info.provider" :aria-label="PROVIDERS[info.provider].tool"
      class="border-b border-surface-border py-2">
      <h3 class="text-[14px] font-semibold">{{ PROVIDERS[info.provider].tool }}</h3>
      <div v-if="!info.installed" class="row">
        <span>Not installed</span>
        <Btn @click="providerPage(info.provider)">Get {{ PROVIDERS[info.provider].tool }}</Btn>
      </div>
      <template v-else>
        <p v-if="info.problem" role="alert" class="py-1 text-[13px] text-danger">{{ info.problem }}</p>
        <SettingRow v-if="info.version" label="Version"><span class="text-[13px]">{{ info.version }}</span></SettingRow>
        <!-- Not a SettingRow: its label would pass a click on the text to the button. -->
        <div class="row">
          <span>Signed in</span>
          <span class="flex items-center gap-2 text-[13px]">
            {{ info.signedIn ? "Yes" : "No" }}
            <Btn v-if="info.signedIn" :disabled="!!providers.signingIn" @click="leaving = info.provider">Sign out</Btn>
            <Btn v-else-if="providers.signingIn !== info.provider" variant="primary"
              :disabled="!!providers.signingIn" @click="enter(info.provider)">Sign in</Btn>
          </span>
        </div>
        <div v-if="providers.signingIn === info.provider" class="flex items-center gap-2 pb-2 text-[13px]">
          <span role="status" class="flex-1 text-surface-muted">Finish in your browser</span>
          <Btn @click="cancelSignIn">Cancel</Btn>
        </div>
        <SettingRow v-if="info.plan" label="Plan"><span class="text-[13px] capitalize">{{ info.plan }}</span></SettingRow>
        <SettingRow v-for="limit in info.limits" :key="limit.label" :label="limit.label"
          :hint="limit.resetsAt ? `Resets ${new Date(limit.resetsAt * 1000).toLocaleString()}` : undefined">
          <span class="flex items-center gap-2 text-[12px]">
            <progress class="w-24" max="100" :value="limit.used" :aria-label="limit.label" />
            {{ Math.round(limit.used) }}% used
          </span>
        </SettingRow>
      </template>
    </section>

    <Btn class="mt-3" :disabled="providers.loading" @click="loadProviders(true)">Check again</Btn>
    <p class="py-3 text-[12px] text-surface-muted">
      Text is sent only when you click Send, to the provider you chose. It uses your own plan.
    </p>
    <ConfirmModal v-if="leaving" :title="`Sign out of ${PROVIDERS[leaving].tool}?`" confirm-label="Sign out" danger
      message="This also signs you out in Terminal, and in T3 Code if it shares this sign-in."
      @close="leaving = undefined" @confirm="leave" />
  </div>
</template>

<style scoped>
.row { display:flex; align-items:center; justify-content:space-between; gap:12px; padding:12px 0; font-size:13.5px; font-weight:500; }
</style>
