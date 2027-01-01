<script setup lang="ts">
// Shows what decide() asks.
import { questions } from "../lib/overlay";
import Btn from "./Btn.vue";
import Decision from "./Decision.vue";
</script>

<template>
  <Decision v-for="q in questions" :key="q.id" :title="q.title" @close="q.answer(false)"
    @turn="q.still && !q.still() && q.answer(false)">
    <p v-if="q.message">{{ q.message }}</p>
    <template #actions>
      <Btn autofocus @click="q.answer(false)">Cancel</Btn>
      <Btn :variant="q.danger ? 'danger' : 'primary'" @click="q.answer(true)">{{ q.confirm }}</Btn>
    </template>
  </Decision>
</template>
