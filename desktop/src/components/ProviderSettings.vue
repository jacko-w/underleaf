<script setup lang="ts">
// The author's own AI command-line tools: whether each can be used, and signing in and out.
// Checking them sends no prompt.
import { onMounted } from "vue";
import { newConversation } from "../lib/chat";
import { decide } from "../lib/overlay";
import {
  cancelSignIn, loadProviders, providerPage, PROVIDERS, providers, signIn, signOut, type ProviderId,
} from "../lib/providers";
import Btn from "./Btn.vue";

async function leave(provider: ProviderId) {
  const ok = await decide({
    title: `Sign out of ${PROVIDERS[provider].tool}?`,
    message: "This also signs you out in Terminal, and in T3 Code if it shares this sign-in.",
    confirm: "Sign out",
    danger: true,
  });
  if (!ok) return;
  // The conversation belongs to the account that is going.
  newConversation();
  await signOut(provider);
}

function enter(provider: ProviderId) {
  newConversation();
  void signIn(provider);
}

const plan = (name: string) => `${name.charAt(0).toUpperCase()}${name.slice(1)} plan`;

onMounted(() => void loadProviders());
</script>

<template>
  <div class="px-2.5">
    <p v-if="providers.loading" role="status" class="pb-3 text-[13px] text-surface-muted">Checking your AI tools…</p>
    <p v-if="providers.error" role="alert" class="pb-3 text-[13px] text-danger">{{ providers.error }}</p>
    <p v-if="providers.signInError" role="alert" class="pb-3 text-[13px] text-danger">{{ providers.signInError }}</p>

    <section v-for="info in providers.list" :key="info.provider" :aria-label="PROVIDERS[info.provider].tool" class="mb-6">
      <div class="flex items-center gap-3">
        <div class="min-w-0 flex-1">
          <h3 class="text-[14px] font-semibold" :title="info.version ? `Version ${info.version}` : undefined">
            {{ PROVIDERS[info.provider].tool }}
          </h3>
          <p class="text-[12.5px] text-surface-muted">
            <span v-if="!info.installed">Not installed</span>
            <span v-else-if="providers.signingIn === info.provider" role="status">Finish in your browser</span>
            <span v-else-if="!info.signedIn">Signed out</span>
            <span v-else>Signed in{{ info.plan ? ` · ${plan(info.plan)}` : "" }}</span>
          </p>
        </div>
        <Btn v-if="!info.installed" @click="providerPage(info.provider)">Get {{ PROVIDERS[info.provider].tool }}</Btn>
        <Btn v-else-if="providers.signingIn === info.provider" @click="cancelSignIn">Cancel</Btn>
        <Btn v-else-if="info.signedIn" :disabled="!!providers.signingIn" @click="leave(info.provider)">Sign out…</Btn>
        <Btn v-else :disabled="!!providers.signingIn" @click="enter(info.provider)">Sign in</Btn>
      </div>
      <p v-if="info.installed && info.problem" role="alert" class="pt-1 text-[12.5px] text-danger">{{ info.problem }}</p>
      <div v-for="limit in info.installed ? info.limits : []" :key="limit.label" class="flex items-center gap-2 pt-1.5 text-[12px] text-surface-muted"
        :title="limit.resetsAt ? `Resets ${new Date(limit.resetsAt * 1000).toLocaleString()}` : undefined">
        <progress class="usage" max="100" :value="limit.used" :aria-label="limit.label" />
        <span class="min-w-0">{{ Math.round(limit.used) }}% used · {{ limit.label }}</span>
      </div>
    </section>

    <Btn class="-ml-3.5" :disabled="providers.loading" @click="loadProviders(true)">Check again</Btn>
  </div>
</template>

<style scoped>
/* WebKit draws its own green and grey bar unless each part is styled. */
.usage { flex:none; width:80px; height:6px; border-radius:3px; overflow:hidden; -webkit-appearance:none; appearance:none; }
.usage::-webkit-progress-bar { background:var(--hover); }
.usage::-webkit-progress-value { border-radius:3px; background:var(--focus); }
</style>
