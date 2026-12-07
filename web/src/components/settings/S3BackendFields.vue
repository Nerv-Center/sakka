<script setup lang="ts">
// The S3 settings of a media backend, shared by the backend card and the Add
// backend form. Edits go straight into the bound object.
import { useI18n } from 'vue-i18n'
import FormField from '@/components/ui/FormField.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import { isBlank, type S3Fields, type S3RequiredField } from './s3BackendFields'

const fields = defineModel<S3Fields>({ required: true })
const props = withDefaults(defineProps<{
  hasAccessKey?: boolean
  hasSecretKey?: boolean
  /** Required settings the last Save or Add found blank; each shows "Required" until filled in. */
  missing?: readonly S3RequiredField[]
}>(), { hasAccessKey: false, hasSecretKey: false, missing: () => [] })

const { t } = useI18n()

function shownMissing(field: S3RequiredField): boolean {
  return props.missing.includes(field) && isBlank(fields.value, field)
}

function hint(field: S3RequiredField, otherwise?: string): string | undefined {
  return shownMissing(field) ? t('settings.mediaSettings.backends.required') : otherwise
}
</script>

<template>
  <FormField layout="row" :label="t('settings.mediaSettings.backends.endpointLabel')" :hint="hint('endpoint')" :invalid="shownMissing('endpoint')">
    <input
      v-model="fields.endpoint"
      type="text"
      :placeholder="t('settings.mediaSettings.backends.endpointPlaceholder')"
      :aria-invalid="shownMissing('endpoint') || undefined"
      class="input-base font-mono"
    >
  </FormField>

  <FormField layout="row" :label="t('settings.mediaSettings.backends.bucketLabel')" :hint="hint('bucket')" :invalid="shownMissing('bucket')">
    <input
      v-model="fields.bucket"
      type="text"
      :placeholder="t('settings.mediaSettings.backends.bucketPlaceholder')"
      :aria-invalid="shownMissing('bucket') || undefined"
      class="input-base font-mono"
    >
  </FormField>

  <FormField layout="row" :label="t('settings.mediaSettings.backends.regionLabel')" :hint="t('settings.mediaSettings.backends.regionHint')">
    <input
      v-model="fields.region"
      type="text"
      :placeholder="t('settings.mediaSettings.backends.regionPlaceholder')"
      class="input-base font-mono"
    >
  </FormField>

  <FormField layout="row" :label="t('settings.mediaSettings.backends.publicUrlLabel')" :hint="hint('publicUrl')" :invalid="shownMissing('publicUrl')">
    <input
      v-model="fields.publicUrl"
      type="text"
      :placeholder="t('settings.mediaSettings.backends.publicUrlPlaceholder')"
      :aria-invalid="shownMissing('publicUrl') || undefined"
      class="input-base font-mono"
    >
  </FormField>

  <FormField
    layout="row"
    :label="t('settings.mediaSettings.backends.accessKeyLabel')"
    :hint="hint('accessKey', hasAccessKey ? t('settings.mediaSettings.backends.keyReplaceHint') : undefined)"
    :invalid="shownMissing('accessKey')"
  >
    <input
      v-model="fields.accessKey"
      type="password"
      :placeholder="hasAccessKey ? '********' : 'AKIA...'"
      :aria-invalid="shownMissing('accessKey') || undefined"
      class="input-base font-mono"
    >
  </FormField>

  <FormField
    layout="row"
    :label="t('settings.mediaSettings.backends.secretKeyLabel')"
    :hint="hint('secretKey', hasSecretKey ? t('settings.mediaSettings.backends.keyReplaceHint') : undefined)"
    :invalid="shownMissing('secretKey')"
  >
    <input
      v-model="fields.secretKey"
      type="password"
      :placeholder="hasSecretKey ? '********' : 'wJal...'"
      :aria-invalid="shownMissing('secretKey') || undefined"
      class="input-base font-mono"
    >
  </FormField>

  <div class="flex items-center justify-between gap-4 border-t border-admin-border py-3">
    <div>
      <span class="text-[13.5px] text-admin-fg">{{ t('settings.mediaSettings.backends.pathStyleLabel') }}</span>
      <p class="text-xs text-admin-muted mt-0.5">{{ t('settings.mediaSettings.backends.pathStyleHint') }}</p>
    </div>
    <ToggleSwitch
      :model-value="fields.pathStyle"
      :aria-label="t('settings.mediaSettings.backends.pathStyleLabel')"
      @update:model-value="fields.pathStyle = $event"
    />
  </div>
</template>
