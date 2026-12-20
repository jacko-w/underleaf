<script setup lang="ts">
import { state } from "../lib/store";
import Modal from "./Modal.vue";
import Btn from "./Btn.vue";
import WordCount from "./WordCount.vue";
</script>

<template>
  <Modal title="Word Count" width="24rem" @close="state.ui.wordCountOpen = false">
    <WordCount />
    <template #footer>
      <Btn variant="primary" @click="state.ui.wordCountOpen = false">Close</Btn>
    </template>
  </Modal>
</template>
