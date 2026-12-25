<script setup lang="ts">
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { createTheme } from '@/api/client'
import type { ThemeInfo } from '@/api/types'
import BaseModal from '@/components/ui/BaseModal.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import FormField from '@/components/ui/FormField.vue'
import { toErrorMessage } from '@/utils/error'

/** Asks for the copy's name and creates it, edits included; a refusal shows its text and keeps the dialog open. */
const props = defineProps<{ theme: string }>()
const emit = defineEmits<{ created: [theme: ThemeInfo]; close: [] }>()
const { t } = useI18n()

const name = ref(`${props.theme}-copy`)
const saving = ref(false)
const error = ref('')

async function submit() {
  const trimmed = name.value.trim()
  if (!trimmed || saving.value) return
  saving.value = true
  error.value = ''
  try {
    emit('created', await createTheme({ name: trimmed, from: props.theme, copy_settings: true }))
  } catch (e: unknown) {
    error.value = toErrorMessage(e, t('theme.duplicateThemeDialog.failed'))
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <BaseModal :title="t('theme.duplicateThemeDialog.title', { theme })" width="440px" :dismissible="!saving" initial-focus="input" @close="emit('close')">
    <form id="duplicate-theme-form" class="px-5 py-4" @submit.prevent="submit">
      <ErrorBanner v-if="error" role="alert" :message="error" @dismiss="error = ''" />
      <FormField :label="t('theme.duplicateThemeDialog.name')">
        <template #default="{ id }">
          <input :id="id" v-model="name" type="text" class="input-base" :readonly="saving">
        </template>
      </FormField>
    </form>
    <template #footer>
      <button type="button" class="btn-secondary" :disabled="saving" @click="emit('close')">{{ t('common.cancel') }}</button>
      <button type="submit" form="duplicate-theme-form" class="btn-primary" :disabled="saving || !name.trim()">{{ t('theme.duplicateThemeDialog.duplicate') }}</button>
    </template>
  </BaseModal>
</template>
