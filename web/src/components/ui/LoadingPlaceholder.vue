<script setup lang="ts">
withDefaults(defineProps<{ text?: string; spinner?: boolean }>(), {
  text: 'Loading…',
  spinner: false,
})
</script>

<template>
  <div class="text-sm text-gray-400 py-12 text-center flex flex-col items-center gap-2">
    <div v-if="spinner" class="i-carbon-renew text-xl text-gray-300 animate-spin"></div>
    {{ text }}
  </div>
</template>
