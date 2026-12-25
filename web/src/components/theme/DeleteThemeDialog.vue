<script setup lang="ts">
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { deleteTheme } from '@/api/client'
import ConfirmModal from '@/components/ui/ConfirmModal.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import { toErrorMessage } from '@/utils/error'

/** Asks before deleting a theme and deletes it; a refusal shows its text and keeps the dialog open. */
const props = defineProps<{ theme: string; fallbackFocus?: () => HTMLElement | null }>()
const emit = defineEmits<{ deleted: []; close: [] }>()
const { t } = useI18n()

const deleting = ref(false)
const error = ref('')

async function confirmDelete() {
  deleting.value = true
  error.value = ''
  try {
    await deleteTheme(props.theme)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, t('theme.deleteThemeDialog.failed'))
    deleting.value = false
    return
  }
  // Still busy: the parent may take a moment to remove the dialog.
  emit('deleted')
}
</script>

<template>
  <ConfirmModal
    :title="t('theme.deleteThemeDialog.title', { theme })"
    :details="[t('theme.deleteThemeDialog.lost'), t('theme.deleteThemeDialog.permanent')]"
    :confirm-label="t('common.delete')"
    :loading="deleting"
    :dismissible="!deleting"
    :fallback-focus="fallbackFocus"
    @confirm="confirmDelete"
    @cancel="emit('close')"
  >
    <template #content>
      <ErrorBanner v-if="error" role="alert" :message="error" :dismissible="false" class="mt-3" />
    </template>
  </ConfirmModal>
</template>
