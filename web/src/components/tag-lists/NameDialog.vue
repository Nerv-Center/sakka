<script setup lang="ts">
import { nextTick, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import BaseModal from '@/components/ui/BaseModal.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import FormField from '@/components/ui/FormField.vue'
import { failureText, isNameRefusal } from './failure'

/** A dialog with one name field: a new list or tag, or a list's new name; the slot holds further fields. `run` does the request and may return a value, which `done` passes on; a refusal shows its text under the name and keeps the dialog open. */
const props = defineProps<{
  title: string
  confirmLabel: string
  initialName?: string
  run: (name: string) => Promise<unknown>
}>()
const emit = defineEmits<{ done: [result: unknown]; close: [] }>()
const { t } = useI18n()

const name = ref(props.initialName ?? '')
const saving = ref(false)
const error = ref('')
const nameError = ref('')
const input = ref<HTMLInputElement | null>(null)

async function submit() {
  const trimmed = name.value.trim()
  if (!trimmed || saving.value) return
  saving.value = true
  error.value = ''
  nameError.value = ''
  try {
    emit('done', await props.run(trimmed))
  } catch (e) {
    const message = failureText(t, 'tagLists.notSaved', e)
    if (isNameRefusal(e)) nameError.value = message
    else error.value = message
  } finally {
    saving.value = false
    if (nameError.value) { await nextTick(); input.value?.focus() }
  }
}
</script>

<template>
  <BaseModal :title="title" width="440px" :dismissible="!saving" initial-focus="input" @close="emit('close')">
    <form id="name-form" class="px-5 py-4 space-y-3" @submit.prevent="submit">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />
      <FormField :label="t('tagLists.name')" :hint="nameError" :invalid="nameError !== ''">
        <template #default="{ id, hintId }">
          <input :id="id" ref="input" v-model="name" type="text" class="input-base" :disabled="saving" :aria-invalid="nameError !== '' || undefined" :aria-describedby="nameError ? hintId : undefined" />
        </template>
      </FormField>
      <slot :saving="saving" />
    </form>
    <template #footer>
      <button type="button" class="btn-secondary" :disabled="saving" @click="emit('close')">{{ t('common.cancel') }}</button>
      <button type="submit" form="name-form" class="btn-primary" data-testid="name-save" :disabled="saving || !name.trim()">{{ confirmLabel }}</button>
    </template>
  </BaseModal>
</template>
