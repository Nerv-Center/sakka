<script setup lang="ts">
defineProps<{
  title: string
  /** Small muted line under the title (e.g. FirewallPage's "Decides which
   *  visitors reach your site."). Omit for the plain single-line header
   *  every other call site already uses. */
  subtitle?: string
  count?: string | number
}>()
</script>

<template>
  <div class="px-8 py-5 bg-admin-surface border-b border-admin-border flex flex-wrap gap-y-2 items-center gap-4 shrink-0">
    <div>
      <h1 class="text-xl font-semibold text-admin-fg">{{ title }}</h1>
      <p v-if="subtitle" class="text-xs text-admin-muted mt-0.5">{{ subtitle }}</p>
    </div>
    <span v-if="count !== undefined" data-testid="page-header-count" class="text-sm text-admin-muted">{{ count }}</span>
    <div class="flex-1"></div>
    <slot name="actions" />
  </div>
</template>
