<script setup lang="ts">
import { useI18n } from 'vue-i18n'

const props = withDefaults(defineProps<{ text?: string; spinner?: boolean }>(), {
  spinner: false,
})

const { t } = useI18n()
</script>

<template>
  <div class="text-sm text-admin-muted py-12 text-center flex flex-col items-center gap-2">
    <div v-if="spinner" class="i-carbon-renew text-xl text-admin-muted animate-spin"></div>
    {{ props.text ?? t('ui.loadingPlaceholder.loading') }}
  </div>
</template>
