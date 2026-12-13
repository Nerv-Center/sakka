<script setup lang="ts">
// Each colour draws an admin fill with the text colour the palette tests measure on it: the accent tint for spaces
// and categories, the status tints for included and excluded tags, and the Draft, Scheduled and Published badge
// colours for status. The remove button takes the pill's text colour.
withDefaults(defineProps<{
  color?: 'gray' | 'accent' | 'included' | 'excluded' | 'draft' | 'scheduled' | 'published'
}>(), {
  color: 'gray',
})

defineEmits<{
  remove: []
}>()
</script>

<template>
  <span
    class="inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-xs ring-1"
    :class="{
      'bg-admin-accent-soft text-admin-fg ring-admin-border': color === 'gray',
      'bg-admin-accent-soft text-admin-accent-text ring-admin-border': color === 'accent',
      'bg-admin-success-soft text-admin-success-text ring-admin-success-border': color === 'included' || color === 'published',
      'bg-admin-danger-soft text-admin-danger-text ring-admin-danger-border': color === 'excluded',
      'bg-admin-warning-soft text-admin-warning-text ring-admin-warning-border': color === 'draft',
      'filter-pill--scheduled ring-admin-border': color === 'scheduled',
    }"
  >
    <slot />
    <button
      class="bg-transparent border-none cursor-pointer p-0 text-xs leading-none"
      :class="{ 'text-admin-muted hover:text-admin-fg': color === 'gray' }"
      @click="$emit('remove')"
    >&times;</button>
  </span>
</template>

<style scoped>
/* The Scheduled badge's fill and text (Badge.vue). */
.filter-pill--scheduled { background: color-mix(in srgb, var(--admin-accent) 16%, var(--admin-surface)); color: var(--admin-accent-text); }
</style>
