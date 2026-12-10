<script setup lang="ts">
withDefaults(defineProps<{ icon?: string; compact?: boolean; actionLabel?: string; actionDisabled?: boolean }>(), {
  compact: false,
  actionDisabled: false,
})
defineEmits<{ action: [] }>()
</script>

<template>
  <div
    class="text-sm text-admin-muted text-center flex flex-col items-center gap-2"
    :class="compact ? 'py-4' : 'py-12'"
  >
    <div v-if="icon" :class="icon" class="text-3xl text-admin-muted"></div>
    <slot />
    <button
      v-if="actionLabel"
      type="button"
      class="btn-secondary empty-state__action mt-1 inline-flex items-center gap-1.5"
      :disabled="actionDisabled"
      @click="$emit('action')"
    >
      <span class="i-carbon-add" aria-hidden="true"></span>
      {{ actionLabel }}
    </button>
  </div>
</template>

<style scoped>
/* Phones: the action button is at least 44 px high, like the other phone tap targets. */
@media (max-width: 700px) {
  .empty-state__action { min-height: 44px; }
}
</style>
