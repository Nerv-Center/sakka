<script setup lang="ts">
import SectionCard from './SectionCard.vue'

defineProps<{
  label: string
  value: string | number
  valueClass?: string
}>()
</script>

<template>
  <SectionCard>
    <div class="text-sm text-gray-500 mb-1">{{ label }}</div>
    <div class="text-2xl font-semibold" :class="valueClass ?? 'text-gray-900'">{{ value }}</div>
  </SectionCard>
</template>
