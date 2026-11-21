<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import BaseModal from './BaseModal.vue'

withDefaults(defineProps<{
  title: string
  message: string
  confirmLabel?: string
  cancelLabel?: string
  variant?: 'danger' | 'primary'
  loading?: boolean
}>(), {
  variant: 'danger',
})

const emit = defineEmits<{
  confirm: []
  cancel: []
}>()

const { t } = useI18n()
</script>

<template>
  <BaseModal :title="title" @close="emit('cancel')">
    <div class="px-5 py-4 text-sm text-admin-muted">
      {{ message }}
    </div>

    <template #footer>
      <button
        class="btn-secondary"
        data-testid="confirm-modal-cancel"
        :disabled="loading"
        @click="emit('cancel')"
      >
        {{ cancelLabel || t('ui.confirmModal.cancel') }}
      </button>
      <button
        :class="variant === 'primary' ? 'btn-primary' : 'btn-danger'"
        data-testid="confirm-modal-confirm"
        :disabled="loading"
        @click="emit('confirm')"
      >
        {{ loading ? t('common.loading') : (confirmLabel || t('ui.confirmModal.confirm')) }}
      </button>
    </template>
  </BaseModal>
</template>
