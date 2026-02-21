<script setup lang="ts">
defineProps<{
  label: string
  hint?: string
}>()
</script>

<template>
  <div>
    <label class="block text-xs text-gray-500 mb-1">{{ label }}</label>
    <slot />
    <div v-if="hint" class="text-[10px] text-gray-400 mt-0.5">{{ hint }}</div>
  </div>
</template>
