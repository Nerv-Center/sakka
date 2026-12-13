<script setup lang="ts">
defineProps<{
  /** UnoCSS icon class, e.g. 'i-carbon-trash-can' */
  icon: string
  /** Accessible label (rendered as title + aria-label) */
  label: string
  /** Color intent — controls hover color */
  variant?: 'default' | 'danger'
  /** Size of the button */
  size?: 'sm' | 'md'
  disabled?: boolean
}>()

defineEmits<{ click: [] }>()
</script>

<template>
  <button
    type="button"
    :title="label"
    :aria-label="label"
    :disabled="disabled"
    class="inline-flex items-center justify-center rounded transition-colors border-none cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed"
    :class="[
      size === 'sm' ? 'w-6 h-6' : 'w-7 h-7',
      variant === 'danger'
        ? 'text-admin-muted hover:text-admin-danger-text hover:bg-admin-danger-soft'
        : 'text-admin-muted hover:text-admin-fg hover:bg-admin-accent-soft',
    ]"
    @click="$emit('click')"
  >
    <div :class="[icon, size === 'sm' ? 'text-xs' : 'text-sm']" />
  </button>
</template>
