<script setup lang="ts">
const props = defineProps<{
  variant: string
  size?: 'sm' | 'xs'
}>()

// theme-palette-file: named status/colour variants — each entry is a
// self-contained light pill (bg-*-50 + text-*-NNN), not a UI accent.
const variantClasses: Record<string, string> = {
  draft:     'bg-amber-50 text-amber-700',
  published: 'bg-emerald-50 text-emerald-700',
  scheduled: 'bg-indigo-50 text-indigo-700',
  pinned:    'bg-indigo-50 text-indigo-600',
  unlisted:  'bg-admin-accent-soft text-admin-muted',
  wiki:      'bg-blue-50 text-blue-600',
  notes:     'bg-amber-50 text-amber-600',
  gray:      'bg-admin-accent-soft text-admin-muted',
  indigo:    'bg-indigo-50 text-indigo-600',
  emerald:   'bg-emerald-50 text-emerald-700',
  red:       'bg-red-50 text-red-600',
  purple:    'bg-purple-50 text-purple-600',
  blue:      'bg-blue-50 text-blue-600',
}
</script>

<template>
  <span
    class="inline-block rounded-full font-medium"
    :class="[
      size === 'xs' ? 'px-1.5 py-0.5 text-[10px]' : 'px-2 py-0.5 text-xs',
      variantClasses[variant] ?? 'bg-admin-accent-soft text-admin-muted',
    ]"
  >
    <slot />
  </span>
</template>
