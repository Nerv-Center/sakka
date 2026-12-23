<script setup lang="ts">
import { useLocale } from '@/composables/useLocale'

const props = withDefaults(defineProps<{
  modelValue: string
  time?: boolean
}>(), {
  time: false,
})

const emit = defineEmits<{
  'update:modelValue': [value: string]
}>()

const { locale } = useLocale()

function handleInput(event: Event) {
  const input = event.target as HTMLInputElement
  // The browser reports a time that is only partly entered as an empty value.
  if (props.time && !input.value && input.validity.badInput) return
  emit('update:modelValue', input.value)
}
</script>

<template>
  <input
    :value="modelValue"
    :type="props.time ? 'datetime-local' : 'date'"
    :lang="locale || undefined"
    class="text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface text-admin-fg outline-none focus:border-admin-accent"
    @input="handleInput"
  >
</template>
