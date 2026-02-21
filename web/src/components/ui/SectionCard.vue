<script setup lang="ts">
defineProps<{
  title?: string
}>()
</script>

<template>
  <div class="bg-white rounded-lg border border-gray-200 p-5">
    <template v-if="$slots.header">
      <slot name="header" />
    </template>
    <h2 v-else-if="title" class="text-sm font-semibold text-gray-900 mb-4">{{ title }}</h2>
    <slot />
  </div>
</template>
