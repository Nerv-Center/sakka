<script setup lang="ts">
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { deleteTheme } from '@/api/client'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import { toErrorMessage } from '@/utils/error'

/** Asks before deleting a theme and deletes it; a refusal shows its text and keeps the dialog open. */
const props = defineProps<{ theme: string }>()
const emit = defineEmits<{ deleted: []; close: [] }>()
const { t } = useI18n()

const deleting = ref(false)
const error = ref('')

async function confirmDelete() {
  deleting.value = true
  error.value = ''
  try {
    await deleteTheme(props.theme)
    emit('deleted')
  } catch (e: unknown) {
    error.value = toErrorMessage(e, t('theme.deleteThemeDialog.failed'))
  } finally {
    deleting.value = false
  }
}
</script>

<template>
  <ConfirmModal
    :title="t('theme.deleteThemeDialog.title', { theme })"
    :details="[t('theme.deleteThemeDialog.lost'), t('theme.deleteThemeDialog.permanent')]"
    :confirm-label="t('common.delete')"
    :loading="deleting"
    :dismissible="!deleting"
    @confirm="confirmDelete"
    @cancel="emit('close')"
  >
    <template #content>
      <div v-if="error" role="alert" class="mt-3 px-4 py-3 rounded-lg bg-admin-danger-soft text-admin-danger-text text-sm">{{ error }}</div>
    </template>
  </ConfirmModal>
</template>
