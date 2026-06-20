<script setup lang="ts">
import { useI18n } from 'vue-i18n'

withDefaults(defineProps<{
  message: string
  dismissible?: boolean
}>(), {
  dismissible: true,
})

defineEmits<{
  dismiss: []
}>()

const { t } = useI18n()
</script>

<template>
  <div class="mb-4 px-4 py-3 rounded-lg bg-red-50 text-red-700 text-sm flex items-center gap-2">
    {{ message }}
    <button
      v-if="dismissible"
      class="ml-auto text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer text-xs"
      @click="$emit('dismiss')"
    >
      {{ t('ui.errorBanner.dismiss') }}
    </button>
  </div>
</template>
