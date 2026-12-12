<script setup lang="ts">
/**
 * Sets one account's upload allowance: the site default, no limit, or a
 * custom size of at least 1 MB. Emits `saved` with the stored allowance
 * so the caller can update its row; a refused save keeps the dialog open
 * with the server's message.
 */
import { computed, ref, useId } from 'vue'
import { useI18n } from 'vue-i18n'
import BaseModal from '@/components/ui/BaseModal.vue'
import ByteSizeInput from '@/components/ui/ByteSizeInput.vue'
import { formatSize } from '@/components/media/media-file'
import { MIN_ALLOWANCE_BYTES } from '@/components/media/upload-usage'
import { updateUploadAllowance } from '@/api/users'
import type { UploadAllowance, UserEntry } from '@/api/types'
import { toErrorMessage } from '@/utils/error'

type Choice = UploadAllowance['kind']

const props = defineProps<{
  user: UserEntry
  /** The site default allowance; null or 0 means no default. */
  defaultAllowanceBytes: number | null
}>()

const emit = defineEmits<{
  saved: [allowance: UploadAllowance]
  close: []
}>()

const { t } = useI18n()
const group = useId()
const errorId = useId()

const choice = ref<Choice>(props.user.upload_allowance.kind)
const customBytes = ref<number | null>(props.user.upload_allowance.kind === 'bytes' ? props.user.upload_allowance.bytes ?? null : null)
/** The size input holds text that is not a size; `customBytes` is stale. */
const customInvalid = ref(false)
const error = ref('')
const saving = ref(false)
/** An error belongs to the size input while Custom is chosen, otherwise to
 *  the choice as a whole. */
const inputError = computed(() => !!error.value && choice.value === 'bytes')
const groupError = computed(() => !!error.value && choice.value !== 'bytes')

const title = computed(() => t('pages.usersPage.allowanceDialog.title', { username: props.user.username }))

const defaultLabel = computed(() => t('pages.usersPage.allowanceDialog.default', {
  size: props.defaultAllowanceBytes && props.defaultAllowanceBytes > 0
    ? formatSize(props.defaultAllowanceBytes)
    : t('pages.usersPage.uploads.noLimit'),
}))

const options = computed<{ value: Choice, label: string }[]>(() => [
  { value: 'default', label: defaultLabel.value },
  { value: 'none', label: t('pages.usersPage.uploads.noLimit') },
  { value: 'bytes', label: t('pages.usersPage.allowanceDialog.custom') },
])

function handleChoice(value: Choice) {
  choice.value = value
  error.value = ''
}

function onCustomBytes(value: number | null) {
  customBytes.value = value
  error.value = ''
}

async function handleSave() {
  let allowance: 'default' | 'none' | number
  if (choice.value === 'bytes') {
    if (customInvalid.value || customBytes.value === null || customBytes.value < MIN_ALLOWANCE_BYTES) {
      error.value = t('pages.usersPage.allowanceDialog.minimum')
      return
    }
    allowance = customBytes.value
  } else {
    allowance = choice.value
  }
  saving.value = true
  error.value = ''
  try {
    emit('saved', await updateUploadAllowance(props.user.id, allowance))
  } catch (e: unknown) {
    error.value = toErrorMessage(e, t('pages.usersPage.allowanceDialog.saveFailed'))
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <BaseModal
    :title="title"
    width="440px"
    :dismissible="!saving"
    @close="emit('close')"
  >
    <div class="px-5 py-4 text-sm">
      <p class="text-admin-muted mt-0 mb-3">{{ t('pages.usersPage.allowanceDialog.uses', { size: formatSize(user.upload_used_bytes) }) }}</p>
      <fieldset class="m-0 p-0 border-0 min-w-0" :aria-describedby="groupError ? errorId : undefined">
        <legend class="sr-only">{{ title }}</legend>
        <label v-for="opt in options" :key="opt.value" class="flex items-center gap-2 py-1.5 cursor-pointer">
          <input
            type="radio"
            :name="group"
            :value="opt.value"
            :checked="choice === opt.value"
            class="accent-admin-accent m-0"
            @change="handleChoice(opt.value)"
          >{{ opt.label }}
        </label>
        <div class="ml-6 mt-0.5">
          <ByteSizeInput
            :model-value="customBytes"
            :min="MIN_ALLOWANCE_BYTES"
            empty-unit="MB"
            :disabled="choice !== 'bytes'"
            :invalid="inputError"
            :aria-label="t('pages.usersPage.allowanceDialog.customSize')"
            :aria-describedby="inputError ? errorId : undefined"
            @update:model-value="onCustomBytes"
            @update:invalid="customInvalid = $event"
          />
          <div v-if="inputError" :id="errorId" role="alert" class="mt-1 text-xs text-admin-danger-text">{{ error }}</div>
        </div>
      </fieldset>
      <div v-if="groupError" :id="errorId" role="alert" class="mt-1 text-xs text-admin-danger-text">{{ error }}</div>
    </div>
    <template #footer>
      <button type="button" class="btn-secondary" :disabled="saving" @click="emit('close')">{{ t('common.cancel') }}</button>
      <button type="button" class="btn-primary" :disabled="saving" @click="handleSave">{{ t('common.save') }}</button>
    </template>
  </BaseModal>
</template>
