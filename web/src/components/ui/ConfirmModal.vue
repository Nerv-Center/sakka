<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import BaseModal from './BaseModal.vue'

defineProps<{
  title: string
  message: string
  confirmLabel?: string
  confirmClass?: string
  loading?: boolean
}>()

const emit = defineEmits<{
  confirm: []
  close: []
}>()

const { t } = useI18n()
</script>

<template>
  <BaseModal :title="title" @close="emit('close')">
    <div class="px-5 py-4 text-sm text-admin-muted">
      {{ message }}
    </div>

    <template #footer>
      <button
        class="btn-secondary"
        :disabled="loading"
        @click="emit('close')"
      >
        {{ t('ui.confirmModal.cancel') }}
      </button>
      <button
        class="btn-danger"
        :class="confirmClass"
        :disabled="loading"
        @click="emit('confirm')"
      >
        {{ loading ? t('ui.confirmModal.deleting') : (confirmLabel || t('ui.confirmModal.confirm')) }}
      </button>
    </template>
  </BaseModal>
</template>
