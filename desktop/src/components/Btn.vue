<script setup lang="ts">
withDefaults(defineProps<{ variant?: "primary" | "secondary" | "danger"; disabled?: boolean; type?: "button" | "submit" }>(), {
  variant: "secondary",
  type: "button",
});
</script>

<template>
  <button
    :type="type"
    :disabled="disabled"
    class="btn"
    :class="`btn-${variant}`"
  >
    <slot />
  </button>
</template>
