<script setup lang="ts">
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
        Cancel
      </button>
      <button
        class="btn-danger"
        :class="confirmClass"
        :disabled="loading"
        @click="emit('confirm')"
      >
        {{ loading ? 'Deleting...' : (confirmLabel || 'Confirm') }}
      </button>
    </template>
  </BaseModal>
</template>
