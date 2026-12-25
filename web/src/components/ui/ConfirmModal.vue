<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import BaseModal from './BaseModal.vue'
import ErrorBanner from './ErrorBanner.vue'

withDefaults(defineProps<{
  title: string
  message?: string
  /** Further sentences, each in its own paragraph after the message. */
  details?: string[]
  confirmLabel?: string
  cancelLabel?: string
  variant?: 'danger' | 'primary'
  loading?: boolean
  /** Shown inside the dialog, above the message. */
  error?: string
}>(), {
  variant: 'danger',
})

const emit = defineEmits<{
  confirm: []
  cancel: []
  dismissError: []
}>()

const { t } = useI18n()
</script>

<template>
  <BaseModal :title="title" @close="emit('cancel')">
    <div class="px-5 py-4 text-sm text-admin-muted">
      <ErrorBanner v-if="error" role="alert" :message="error" @dismiss="emit('dismissError')" />
      <template v-if="details?.length">
        <p v-if="message" class="m-0">{{ message }}</p>
        <p v-for="(sentence, i) in details" :key="i" class="m-0 mt-2 first:mt-0">{{ sentence }}</p>
      </template>
      <template v-else>{{ message }}</template>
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
