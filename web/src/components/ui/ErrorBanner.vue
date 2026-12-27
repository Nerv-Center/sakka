<script setup lang="ts">
import { useI18n } from 'vue-i18n'

withDefaults(defineProps<{
  message: string
  dismissible?: boolean
  /** `warning` is for work that was saved and still needs something from the user. */
  tone?: 'error' | 'warning'
  /** One line each, listed under the message. */
  details?: string[]
}>(), {
  dismissible: true,
  tone: 'error',
  details: () => [],
})

defineEmits<{
  dismiss: []
}>()

defineSlots<{
  /** An action next to the message, for example a retry button. */
  default?: () => unknown
}>()

const { t } = useI18n()
</script>

<template>
  <div
    class="mb-4 px-4 py-3 rounded-lg text-sm flex items-center gap-2"
    :class="[
      tone === 'warning' ? 'bg-admin-warning-soft text-admin-warning-text' : 'bg-admin-danger-soft text-admin-danger-text',
      { 'error-banner--details': details.length },
    ]"
    :role="tone === 'warning' ? 'status' : undefined"
  >
    {{ message }}
    <slot />
    <button
      v-if="dismissible"
      type="button"
      class="error-banner-dismiss ml-auto text-inherit hover:underline bg-transparent border-none cursor-pointer text-xs"
      @click="$emit('dismiss')"
    >
      {{ t('ui.errorBanner.dismiss') }}
    </button>
    <ul v-if="details.length" class="error-banner-details">
      <li v-for="(line, i) in details" :key="i">{{ line }}</li>
    </ul>
  </div>
</template>

<style scoped>
.error-banner--details { flex-wrap: wrap; }
.error-banner-details {
  flex-basis: 100%; min-width: 0; margin: 0; padding-left: 18px;
  list-style: disc; overflow-wrap: anywhere;
}
.error-banner-details li + li { margin-top: 2px; }
@media (max-width: 699px) {
  .error-banner--details .error-banner-dismiss { min-height: 44px; padding-inline: 8px; }
}
</style>
