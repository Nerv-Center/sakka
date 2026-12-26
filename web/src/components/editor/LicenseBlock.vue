<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useEditorState } from '@/composables/useEditorState'
import { resolveLicense } from '@/editor/resolveLicense'
import LicensePicker from '@/components/ui/LicensePicker.vue'

const { t } = useI18n()

defineProps<{ zone: 'header' | 'panel' }>()

const { license, selectedSpace, allSpaces, siteConfig, limitedEditing } = useEditorState()

const resolved = computed(() => {
  const space = allSpaces.value.find(s => s.slug === selectedSpace.value)
  return resolveLicense(license.value, space, siteConfig.value)
})

const licenseLabel = computed(() =>
  resolved.value.fromDefault ? t('editor.licenseBlock.siteDefault', { value: resolved.value.name }) : resolved.value.name,
)

function handleUpdate(val: string) {
  license.value = val || null
}
</script>

<template>
  <!-- Header mode: compact inline -->
  <template v-if="zone === 'header'">
    <div class="flex items-center gap-2">
      <div class="i-carbon-license text-sm text-admin-muted shrink-0"></div>
      <span class="text-xs text-admin-muted">
        <span :class="resolved.fromDefault ? 'italic' : ''">{{ licenseLabel }}</span>
      </span>
    </div>
  </template>

  <!-- Panel mode: full selection -->
  <template v-else>
    <div class="p-3">
      <label class="text-xs font-medium text-admin-muted mb-1.5 block">{{ t('editor.licenseBlock.license') }}</label>
      <LicensePicker
        :model-value="license ?? ''"
        size="medium"
        :disabled="limitedEditing"
        :placeholder="t('editor.licenseBlock.siteDefaultPlaceholder', { value: resolved.name })"
        @update:model-value="handleUpdate"
      />
      <p v-if="resolved.fromDefault" class="text-xs text-admin-muted mt-2">
        {{ t('editor.licenseBlock.inheritedHint', { value: resolved.name }) }}
      </p>
    </div>
  </template>
</template>
