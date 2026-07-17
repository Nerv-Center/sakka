<script setup lang="ts">
defineProps<{
  title?: string
  subtitle?: string
  description?: string
  divided?: boolean
}>()
</script>

<template>
  <div class="bg-admin-surface rounded-lg border border-admin-border p-5">
    <template v-if="$slots.header">
      <slot name="header" />
    </template>
    <div v-else-if="title" class="flex items-start justify-between mb-4">
      <div>
        <h2 class="text-sm font-semibold text-admin-fg">{{ title }}</h2>
        <p v-if="subtitle" class="text-xs text-admin-muted mt-0.5">{{ subtitle }}</p>
      </div>
      <slot name="actions" />
    </div>
    <p v-if="description" class="text-xs text-admin-muted mt-1 mb-3">{{ description }}</p>
    <div v-if="divided" class="divide-y divide-admin-border">
      <slot />
    </div>
    <slot v-else />
  </div>
</template>
