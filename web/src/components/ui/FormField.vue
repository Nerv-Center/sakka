<script setup lang="ts">
defineProps<{
  label: string
  hint?: string
}>()
</script>

<template>
  <div>
    <label class="block text-xs text-admin-muted mb-1">
      {{ label }}
      <span v-if="$slots.labelSuffix" class="ml-1.5 inline-flex align-middle"><slot name="labelSuffix" /></span>
    </label>
    <slot />
    <div v-if="hint" class="text-[10px] text-admin-muted mt-0.5">{{ hint }}</div>
  </div>
</template>
