<script setup lang="ts">
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { getInstanceSettings, getLspStatus } from '@/api/client'
import type { LspStatus } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'
import { INSTANCE_SCOPE } from '@/settings/scope'
import SettingRow from '@/components/settings/SettingRow.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import LicensePicker from '@/components/ui/LicensePicker.vue'

const { t } = useI18n()

const values = ref<Record<string, unknown>>({})
const tinymistEnabled = ref(true)
const lspStatus = ref<LspStatus | null>(null)

const error = ref('')

async function loadSettings() {
  const [scope, status] = await Promise.all([getInstanceSettings(), getLspStatus()])
  values.value = (scope.values ?? {}) as Record<string, unknown>
  tinymistEnabled.value = values.value['editor.tinymist_lsp'] !== false
  lspStatus.value = status
}

const { loading } = usePageLoad(loadSettings, error)

</script>

<template>
  <LoadingPlaceholder v-if="loading" :text="t('settings.contentSettings.loadingSettings')" />

  <template v-else>
    <div class="max-w-3xl">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />


      <SectionCard :title="t('settings.contentSettings.defaults.title')" :description="t('settings.contentSettings.defaults.hint')" class="mt-5">
        <SettingRow key-name="site.default_license" :scope="INSTANCE_SCOPE" :initial-value="values['site.default_license']" commit-mode="atomic" rebuild>
          <template #default="{ value, commit, disabled, controlAttrs }">
            <LicensePicker :model-value="String(value ?? '')" size="small" :disabled="disabled" v-bind="controlAttrs" @update:model-value="commit($event)" />
          </template>
        </SettingRow>
        <SettingRow key-name="site.default_visibility" :scope="INSTANCE_SCOPE" :initial-value="values['site.default_visibility']" data-testid="default-visibility" rebuild />
      </SectionCard>

      <SectionCard :title="t('settings.contentSettings.editor.title')" class="mt-5">
        <SettingRow key-name="editor.tinymist_lsp" :scope="INSTANCE_SCOPE" :initial-value="values['editor.tinymist_lsp']" @committed="tinymistEnabled = $event === true" />

        <div
          v-if="lspStatus"
          class="mt-2 flex items-start gap-2 text-xs"
          data-testid="tinymist-status"
        >
          <span
            class="inline-block w-1.5 h-1.5 rounded-full mt-1.5 shrink-0"
            :class="lspStatus.path
              ? 'bg-emerald-500'
              : tinymistEnabled ? 'bg-amber-500' : 'bg-admin-muted'"
          ></span>
          <div v-if="lspStatus.path" class="text-admin-muted">
            {{ t('settings.contentSettings.editor.detectedAt') }} <code class="font-mono text-admin-fg">{{ lspStatus.path }}</code>
            <span class="text-admin-muted">
              ({{ t('settings.contentSettings.editor.via') }} {{ lspStatus.source === 'env' ? 'SAKKA_TINYMIST_PATH' : 'PATH' }})
            </span>
          </div>
          <div v-else-if="tinymistEnabled" class="text-amber-600">
            {{ t('settings.contentSettings.editor.notDetectedLspOn') }}
          </div>
          <div v-else class="text-admin-muted">
            {{ t('settings.contentSettings.editor.notDetectedLspOff') }}
          </div>
        </div>
      </SectionCard>
    </div>
  </template>
</template>
