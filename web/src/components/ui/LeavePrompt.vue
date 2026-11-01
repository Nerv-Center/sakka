<script setup lang="ts">
// The "Leave without saving?" dialog of useLeaveGuard: Stay, Discard, and the
// editor's own save action.
import { useI18n } from 'vue-i18n'
import BaseModal from '@/components/ui/BaseModal.vue'

defineProps<{
  /** The editor's own save label, e.g. "Save" or "Save & build". */
  saveLabel: string
  saving?: boolean
}>()

const emit = defineEmits<{ stay: []; discard: []; save: [] }>()

const { t } = useI18n()
</script>

<template>
  <BaseModal :title="t('ui.leavePrompt.title')" :dismissible="!saving" @close="emit('stay')">
    <template #footer>
      <button class="btn-secondary" data-testid="leave-stay" :disabled="saving" @click="emit('stay')">
        {{ t('ui.leavePrompt.stay') }}
      </button>
      <button class="btn-secondary" data-testid="leave-discard" :disabled="saving" @click="emit('discard')">
        {{ t('ui.leavePrompt.discard') }}
      </button>
      <button class="btn-primary" data-testid="leave-save" :disabled="saving" @click="emit('save')">
        {{ saveLabel }}
      </button>
    </template>
  </BaseModal>
</template>
