<script setup lang="ts">
import { useRouter } from 'vue-router'

const props = withDefaults(defineProps<{
  /** Back button label (e.g. "Components", "Themes") */
  backLabel: string
  /** Route to navigate to on back click */
  backTo: string
  /** Current item name (e.g. "Spoiler", "dark-theme") */
  title: string
  /** Optional badge text (e.g. "Built-in") */
  badge?: string
  /** Optional badge icon class (e.g. "i-carbon-locked") */
  badgeIcon?: string
}>(), {
  badge: undefined,
  badgeIcon: undefined,
})

const router = useRouter()
</script>

<template>
  <button
    class="text-sm text-admin-muted hover:text-admin-fg bg-transparent border-none cursor-pointer flex items-center gap-1 px-2 py-1 rounded hover:bg-admin-accent-soft transition-colors"
    data-testid="editor-back"
    @click="router.push(backTo)"
  >
    <div class="i-carbon-arrow-left text-base"></div>
    {{ backLabel }}
  </button>
  <span class="text-sm font-semibold text-admin-fg">{{ title }}</span>
  <span v-if="badge" class="text-xs text-admin-muted flex items-center gap-1">
    <div v-if="badgeIcon" :class="badgeIcon" class="text-sm"></div>
    {{ badge }}
  </span>
  <slot />
</template>
