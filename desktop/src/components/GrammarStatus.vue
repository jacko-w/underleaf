<script setup lang="ts">
// The grammar check in the line under the text: running, failed, or what it left to look at.
import { openTool, setPlace } from "../lib/desk";
import { grammar, stepSuggestion, stopCheck } from "../lib/grammarActions";
</script>

<template>
  <span class="grammar-status" role="status">
    <template v-if="grammar.running">
      {{ grammar.stopping ? "Stopping…" : "Checking…" }}
      <button v-if="!grammar.stopping" aria-label="Stop checking" @click="stopCheck">Stop</button>
    </template>
    <button v-else-if="grammar.error" class="text-danger" :title="grammar.error" @click="openTool('grammar')">Grammar check failed</button>
    <button v-else-if="grammar.suggestions.length" :ref="setPlace('suggestions')" title="Next suggestion" @click="stepSuggestion(1)">
      {{ grammar.suggestions.length }} {{ grammar.suggestions.length === 1 ? "suggestion" : "suggestions" }} ›
    </button>
    <template v-else>{{ grammar.outcome }}</template>
  </span>
</template>

<style scoped>
button { font-weight:550; }
button:not(.text-danger) { color:var(--action-ink); }
</style>
