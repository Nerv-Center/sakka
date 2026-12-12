<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import type { PreviewStatus } from '@/composables/usePreviewFrame'

defineProps<{ status: PreviewStatus; hasPreview: boolean }>()
defineEmits<{ retry: [] }>()
const { t } = useI18n()
</script>

<template>
  <div v-if="status === 'error'" class="preview-notice" role="alert">
    <span class="i-carbon-warning-alt preview-warning" aria-hidden="true"></span>
    <div class="preview-message">
      <strong>{{ t(hasPreview ? 'ui.previewStatus.updateFailed' : 'ui.previewStatus.unavailable') }}</strong>
      <span v-if="hasPreview">{{ t('ui.previewStatus.previous') }}</span>
    </div>
    <button type="button" class="btn btn-secondary preview-retry" @click="$emit('retry')">
      <span class="i-carbon-renew" aria-hidden="true"></span>{{ t('ui.previewStatus.retry') }}
    </button>
  </div>
  <div v-else-if="status === 'loading'" class="preview-loading" role="status">
    <span class="i-carbon-renew" aria-hidden="true"></span>{{ t('ui.previewStatus.loading') }}
  </div>
</template>

<style scoped>
.preview-notice, .preview-loading {
  display: flex;
  align-items: center;
  gap: .75rem;
  flex-shrink: 0;
  padding: .75rem;
  color: var(--admin-fg);
  background: var(--admin-surface);
  border-bottom: 1px solid var(--admin-border);
  font-size: .8125rem;
}
.preview-warning { color: var(--admin-danger-text); flex-shrink: 0; font-size: 1.125rem; }
.preview-message { display: flex; flex: 1; flex-direction: column; gap: .25rem; min-width: 0; overflow-wrap: anywhere; }
.preview-message strong { font-weight: 600; }
.preview-message span, .preview-loading { color: var(--admin-muted); }
.preview-retry { display: inline-flex; align-items: center; justify-content: center; gap: .375rem; min-height: 44px; min-width: 44px; flex-shrink: 0; }
</style>
