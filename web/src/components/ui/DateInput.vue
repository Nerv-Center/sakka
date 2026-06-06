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
</script>

<template>
  <input
    :value="modelValue"
    :type="props.time ? 'datetime-local' : 'date'"
    :lang="locale || undefined"
    class="text-sm px-2.5 py-1.5 rounded-md border border-admin-border bg-admin-surface text-admin-fg outline-none focus:border-admin-accent"
    @input="emit('update:modelValue', ($event.target as HTMLInputElement).value)"
  >
</template>
