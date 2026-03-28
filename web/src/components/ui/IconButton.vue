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
        ? 'text-gray-350 hover:text-red-500 hover:bg-red-50'
        : 'text-gray-350 hover:text-gray-600 hover:bg-gray-100',
    ]"
    @click="$emit('click')"
  >
    <div :class="[icon, size === 'sm' ? 'text-xs' : 'text-sm']" />
  </button>
</template>
