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
    <div class="px-5 py-4 text-sm text-gray-600">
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
        class="px-3 py-1.5 text-sm rounded-md text-white cursor-pointer transition-colors disabled:opacity-60"
        :class="confirmClass || 'bg-red-500 hover:bg-red-600'"
        :disabled="loading"
        @click="emit('confirm')"
      >
        {{ loading ? 'Deleting...' : (confirmLabel || 'Confirm') }}
      </button>
    </template>
  </BaseModal>
</template>
