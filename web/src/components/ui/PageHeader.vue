<script setup lang="ts">
defineProps<{
  title: string
  count?: string | number
}>()
</script>

<template>
  <div class="px-8 py-5 bg-admin-surface border-b border-admin-border flex items-center gap-4 shrink-0">
    <h1 class="text-xl font-semibold text-admin-fg">{{ title }}</h1>
    <span v-if="count !== undefined" class="text-sm text-admin-muted">{{ count }}</span>
    <div class="flex-1"></div>
    <slot name="actions" />
  </div>
</template>
