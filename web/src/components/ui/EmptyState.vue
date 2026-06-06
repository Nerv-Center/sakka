<script setup lang="ts">
withDefaults(defineProps<{ icon?: string; compact?: boolean }>(), {
  compact: false,
})
</script>

<template>
  <div
    class="text-sm text-admin-muted text-center flex flex-col items-center gap-2"
    :class="compact ? 'py-4' : 'py-12'"
  >
    <div v-if="icon" :class="icon" class="text-3xl text-admin-muted"></div>
    <slot />
  </div>
</template>
