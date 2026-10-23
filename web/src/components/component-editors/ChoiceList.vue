<script setup lang="ts">
// One labelled list of mutually exclusive choices, styled like the option
// lists of the other component editors.
defineProps<{
  label: string
  options: { value: string; label: string }[]
  selected: string
}>()

const emit = defineEmits<{ (e: 'select', value: string): void }>()
</script>

<template>
  <label class="text-xs font-medium text-admin-fg block mb-2">{{ label }}</label>
  <div class="flex flex-col gap-1.5 mb-4">
    <button
      v-for="o in options"
      :key="o.value"
      type="button"
      class="flex flex-col items-start px-3 py-2 rounded-md border transition-colors cursor-pointer text-left"
      :class="selected === o.value
        ? 'bg-admin-accent-soft border-admin-accent text-admin-accent'
        : 'bg-admin-surface border-admin-border text-admin-fg hover:border-admin-muted'"
      :aria-pressed="selected === o.value"
      @click="emit('select', o.value)"
    >
      <span class="text-xs font-medium">{{ o.label }}</span>
    </button>
  </div>
</template>
