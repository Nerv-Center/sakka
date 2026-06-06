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
    <div class="text-sm text-admin-muted mb-1">{{ label }}</div>
    <div class="text-2xl font-semibold" :class="valueClass ?? 'text-admin-fg'">{{ value }}</div>
  </SectionCard>
</template>
