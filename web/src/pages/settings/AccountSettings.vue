<script setup lang="ts">
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { changePassword } from '@/api/client'
import SectionCard from '@/components/ui/SectionCard.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import FormField from '@/components/ui/FormField.vue'
import { toErrorMessage } from '@/utils/error'

const { t } = useI18n()

const currentPassword = ref('')
const newPassword = ref('')
const confirmPassword = ref('')

const submitting = ref(false)
const error = ref('')
const success = ref(false)

function validate(): boolean {
  if (newPassword.value.length < 8) {
    error.value = t('settings.account.password.errorTooShort')
    return false
  }
  if (newPassword.value !== confirmPassword.value) {
    error.value = t('settings.account.password.errorMismatch')
    return false
  }
  return true
}

async function handleSubmit() {
  error.value = ''
  success.value = false

  if (!validate()) return

  submitting.value = true
  try {
    await changePassword(currentPassword.value, newPassword.value)
    success.value = true
    currentPassword.value = ''
    newPassword.value = ''
    confirmPassword.value = ''
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Failed to update password')
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <div class="max-w-2xl">
    <SectionCard :title="t('settings.account.password.heading')">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <div
        v-if="success"
        class="mb-4 flex items-center gap-2 rounded-lg bg-green-50 ring-1 ring-green-200 px-3.5 py-2.5 text-sm text-green-800"
      >
        <div class="i-carbon-checkmark-filled text-green-600 shrink-0" />
        {{ t('settings.account.password.success') }}
      </div>

      <form class="space-y-4" @submit.prevent="handleSubmit">
        <FormField :label="t('settings.account.password.currentLabel')">
          <input
            v-model="currentPassword"
            type="password"
            autocomplete="current-password"
            required
            class="w-full text-sm px-3 py-1.5 border border-gray-200 rounded-md focus:ring-1 focus:ring-indigo-300 focus:border-indigo-300 outline-none"
          >
        </FormField>

        <FormField :label="t('settings.account.password.newLabel')">
          <input
            v-model="newPassword"
            type="password"
            autocomplete="new-password"
            required
            class="w-full text-sm px-3 py-1.5 border border-gray-200 rounded-md focus:ring-1 focus:ring-indigo-300 focus:border-indigo-300 outline-none"
          >
        </FormField>

        <FormField :label="t('settings.account.password.confirmLabel')">
          <input
            v-model="confirmPassword"
            type="password"
            autocomplete="new-password"
            required
            class="w-full text-sm px-3 py-1.5 border border-gray-200 rounded-md focus:ring-1 focus:ring-indigo-300 focus:border-indigo-300 outline-none"
          >
        </FormField>

        <div class="flex justify-end pt-1">
          <button
            type="submit"
            class="btn-primary text-sm"
            :disabled="submitting"
          >
            {{ submitting ? t('settings.account.password.submitting') : t('settings.account.password.submit') }}
          </button>
        </div>
      </form>
    </SectionCard>
  </div>
</template>
