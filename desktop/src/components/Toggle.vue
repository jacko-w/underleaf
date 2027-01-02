<script setup lang="ts">
const model = defineModel<boolean>({ required: true });
</script>

<template>
  <button type="button" role="switch" :aria-checked="model" class="flex h-5 w-8 shrink-0 rounded-full p-0.5"
    :class="model ? 'justify-end bg-[#138654]' : 'bg-[#85958e]'" @click="model = !model">
    <span class="size-4 rounded-full bg-white" />
  </button>
</template>
