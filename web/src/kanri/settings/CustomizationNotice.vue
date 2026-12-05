<script setup lang="ts">
import { useI18n } from 'vue-i18n'

const { t } = useI18n()
</script>

<template>
  <p class="mb-4 max-w-3xl rounded-md border border-admin-border bg-admin-surface px-3 py-2 text-sm text-admin-muted" role="status" data-testid="customization-locked">
    {{ t('kanri.settings.customizationNotice.locked') }} {{ t('kanri.settings.customizationNotice.viewOnly') }}
  </p>
</template>
