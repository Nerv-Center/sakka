<script setup lang="ts">
// theme-palette-file: `color` is a categorical pill palette, not the UI accent.
withDefaults(defineProps<{
  color?: 'gray' | 'indigo' | 'teal' | 'red' | 'amber' | 'emerald'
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
      'bg-indigo-50 text-indigo-700 ring-indigo-200': color === 'indigo',
      'bg-teal-50 text-teal-700 ring-teal-200': color === 'teal',
      'bg-red-50 text-red-700 ring-red-200': color === 'red',
      'bg-amber-50 text-amber-700 ring-amber-200': color === 'amber',
      'bg-emerald-50 text-emerald-700 ring-emerald-200': color === 'emerald',
    }"
  >
    <slot />
    <button
      class="bg-transparent border-none cursor-pointer p-0 text-xs leading-none"
      :class="{
        'text-admin-muted hover:text-admin-fg': color === 'gray',
        'text-indigo-400 hover:text-indigo-700': color === 'indigo',
        'text-teal-400 hover:text-teal-700': color === 'teal',
        'text-red-400 hover:text-red-700': color === 'red',
        'text-amber-400 hover:text-amber-700': color === 'amber',
        'text-emerald-400 hover:text-emerald-700': color === 'emerald',
      }"
      @click="$emit('remove')"
    >&times;</button>
  </span>
</template>
