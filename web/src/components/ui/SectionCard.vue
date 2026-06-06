<script setup lang="ts">
defineProps<{
  title?: string
  divided?: boolean
}>()
</script>

<template>
  <div class="bg-admin-surface rounded-lg border border-admin-border p-5">
    <template v-if="$slots.header">
      <slot name="header" />
    </template>
    <h2 v-else-if="title" class="text-sm font-semibold text-admin-fg mb-4">{{ title }}</h2>
    <div v-if="divided" class="divide-y divide-admin-border">
      <slot />
    </div>
    <slot v-else />
  </div>
</template>
