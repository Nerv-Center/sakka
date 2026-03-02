<script setup lang="ts">
import { useLocale } from '../../composables/useLocale'

defineProps<{
  modelValue: string
}>()

const emit = defineEmits<{
  'update:modelValue': [value: string]
}>()

const { locale } = useLocale()
</script>

<template>
  <input
    :value="modelValue"
    type="datetime-local"
    :lang="locale || undefined"
    class="text-sm px-2.5 py-1.5 rounded-md border border-gray-200 bg-white text-gray-700 outline-none focus:border-indigo-300"
    @input="emit('update:modelValue', ($event.target as HTMLInputElement).value)"
  >
</template>
