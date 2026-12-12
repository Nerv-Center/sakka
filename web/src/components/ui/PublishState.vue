<script setup lang="ts">
// The status next to a Publish button. A failed publish stays shown until the
// editor clears `failed` at the start of the next attempt.
import { usePageEditorI18n } from '@/composables/usePageEditorI18n'

defineProps<{
  dirty: boolean
  failed: boolean
  /** The failed publish wrote part of the change before it stopped. */
  partlyLive?: boolean
}>()

const { t } = usePageEditorI18n()
</script>

<template>
  <span v-if="failed" role="status" data-testid="publish-state" class="text-xs text-admin-danger-text">
    {{ partlyLive ? t('publishFailedPartlyLive') : t('publishFailedPreviousLive') }}
  </span>
  <span v-else-if="dirty" role="status" data-testid="publish-state" class="text-xs text-admin-warning-text">
    {{ t('unpublishedChanges') }}
  </span>
  <span v-else role="status" data-testid="publish-state" class="text-xs text-admin-muted">
    <span class="inline-block w-1.5 h-1.5 rounded-full bg-emerald-400 mr-1"></span>{{ t('published') }}
  </span>
</template>
