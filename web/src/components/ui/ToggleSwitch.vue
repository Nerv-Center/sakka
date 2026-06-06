<script setup lang="ts">
const props = withDefaults(defineProps<{
  modelValue: boolean
  color?: 'indigo' | 'amber'
}>(), {
  color: 'indigo',
})

const emit = defineEmits<{
  'update:modelValue': [value: boolean]
}>()

const colorClass: Record<string, string> = {
  indigo: 'bg-admin-accent',
  amber: 'bg-amber-400',
}
</script>

<template>
  <button
    type="button"
    role="switch"
    :aria-checked="modelValue"
    class="relative inline-flex h-5 w-9 shrink-0 cursor-pointer rounded-full border-none transition-colors"
    :class="modelValue ? colorClass[color] : 'bg-admin-border'"
    @click="emit('update:modelValue', !modelValue)"
  >
    <span
      class="pointer-events-none absolute inset-y-0 my-auto h-4 w-4 rounded-full bg-admin-surface shadow transition-transform"
      :class="modelValue ? 'left-[calc(100%-1.125rem)]' : 'left-0.5'"
    ></span>
  </button>
</template>
