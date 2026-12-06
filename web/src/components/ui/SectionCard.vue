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
    <div v-else-if="title" class="flex items-start justify-between gap-3 mb-4">
      <div class="min-w-0">
        <h2 class="text-sm font-semibold text-admin-fg break-words">
          {{ title }}
          <span v-if="$slots.titleSuffix" class="ml-1.5 inline-flex align-middle gap-1.5"><slot name="titleSuffix" /></span>
        </h2>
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
