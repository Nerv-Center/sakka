<script setup lang="ts">
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { getInstanceSettings, exportSettings, importSettings } from '@/api/client'
import type { SettingsExport } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useLocale, LOCALE_OPTIONS, DATE_FORMAT_OPTIONS } from '@/composables/useLocale'
import { INSTANCE_SCOPE } from '@/settings/scope'
import SettingRow from '@/components/settings/SettingRow.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import { toErrorMessage } from '@/utils/error'

const { t } = useI18n()

const error = ref('')
const values = ref<Record<string, unknown>>({})
const { setLocale, setDateFormat } = useLocale()

async function loadSettings() {
  const scope = await getInstanceSettings()
  values.value = (scope.values ?? {}) as Record<string, unknown>
  setLocale(String(values.value['site.locale'] ?? ''))
  setDateFormat(String(values.value['site.date_format'] ?? 'short'))
}

const { loading } = usePageLoad(loadSettings, error)

// --- Export / Import ---
const exporting = ref(false)
const importing = ref(false)
const importPreview = ref<SettingsExport | null>(null)
const importStatus = ref<'idle' | 'preview' | 'done'>('idle')

async function handleExport() {
  exporting.value = true
  try {
    const data = await exportSettings()
    const blob = new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' })
    const url = URL.createObjectURL(blob)
    const a = document.createElement('a')
    a.href = url
    a.download = `sakka-settings-${new Date().toISOString().slice(0, 10)}.json`
    a.click()
    URL.revokeObjectURL(url)
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Export failed')
  } finally {
    exporting.value = false
  }
}

function handleImportFile(event: Event) {
  const file = (event.target as HTMLInputElement).files?.[0]
  if (!file) return
  const reader = new FileReader()
  reader.onload = () => {
    try {
      const data = JSON.parse(reader.result as string) as SettingsExport
      if (!data.version || !data.settings) {
        error.value = t('settings.generalSettings.exportImport.invalidFile')
        return
      }
      importPreview.value = data
      importStatus.value = 'preview'
    } catch {
      error.value = t('settings.generalSettings.exportImport.invalidJson')
    }
  }
  reader.readAsText(file)
}

async function confirmImport() {
  if (!importPreview.value) return
  importing.value = true
  try {
    // Send the complete parsed export through — including infra/extra when
    // present (v2 files). A v1 file simply lacks those keys, which the
    // client omits from the request rather than sending as empty maps.
    await importSettings(importPreview.value)
    importPreview.value = null
    importStatus.value = 'done'
    await loadSettings()
  } catch (e: unknown) {
    error.value = toErrorMessage(e, 'Import failed')
  } finally {
    importing.value = false
  }
}

function cancelImport() {
  importPreview.value = null
  importStatus.value = 'idle'
}

</script>

<template>
  <LoadingPlaceholder v-if="loading" :text="t('settings.generalSettings.loadingSettings')" />

  <template v-else>
    <div class="max-w-3xl">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <SectionCard :title="t('settings.generalSettings.identity.title')">
        <SettingRow key-name="site.title" :scope="INSTANCE_SCOPE" :initial-value="values['site.title']" rebuild />
        <SettingRow key-name="base_url" :scope="INSTANCE_SCOPE" :initial-value="values['base_url']" format="mono" :placeholder="t('settings.generalSettings.identity.baseUrlPlaceholder')" rebuild />
        <SettingRow key-name="site.description" :scope="INSTANCE_SCOPE" :initial-value="values['site.description']" multiline :placeholder="t('settings.generalSettings.identity.descriptionPlaceholder')" rebuild />
      </SectionCard>

      <SectionCard :title="t('settings.generalSettings.language.title')" class="mt-5">
        <SettingRow key-name="site.locale" :scope="INSTANCE_SCOPE" :initial-value="values['site.locale']" commit-mode="atomic" rebuild @committed="setLocale(String($event ?? ''))">
          <template #default="{ value, commit, disabled, controlAttrs }">
            <SearchSelect :model-value="String(value ?? '')" :options="LOCALE_OPTIONS" :placeholder="t('settings.fields.site.locale.options.none')" :disabled="disabled" :clearable="false" size="sm" class="w-80 max-w-full" v-bind="controlAttrs" @update:model-value="commit($event as string)" />
          </template>
        </SettingRow>
        <SettingRow key-name="site.date_format" :scope="INSTANCE_SCOPE" :initial-value="values['site.date_format']" commit-mode="atomic" rebuild @committed="setDateFormat(String($event ?? 'short'))">
          <template #default="{ value, commit, disabled, controlAttrs }">
            <SearchSelect :model-value="String(value || 'short')" :options="DATE_FORMAT_OPTIONS" :disabled="disabled" :clearable="false" :searchable="false" size="sm" class="w-80 max-w-full" v-bind="controlAttrs" @update:model-value="commit($event as string)" />
          </template>
        </SettingRow>
      </SectionCard>

      <SectionCard :title="t('settings.generalSettings.registration.title')" class="mt-5">
        <SettingRow key-name="registration_open" :scope="INSTANCE_SCOPE" :initial-value="values['registration_open']" />
        <SettingRow key-name="default_role" :scope="INSTANCE_SCOPE" :initial-value="values['default_role']" />
        <SettingRow key-name="invite_ttl_hours" :scope="INSTANCE_SCOPE" :initial-value="values['invite_ttl_hours']" :numeric-min="1" :numeric-max="8760" />
      </SectionCard>

      <SectionCard data-setting-id="export-import" :title="t('settings.generalSettings.exportImport.title')" :description="t('settings.generalSettings.exportImport.hint')" class="mt-5">
        <div class="flex gap-3 items-start">
          <button class="btn-secondary" :disabled="exporting" @click="handleExport">
            <div class="i-carbon-export inline-block mr-1 text-base align-text-bottom" />
            {{ exporting ? t('settings.generalSettings.exportImport.exporting') : t('settings.generalSettings.exportImport.exportBtn') }}
          </button>

          <label class="btn-secondary cursor-pointer inline-flex items-center">
            <div class="i-carbon-upload inline-block mr-1 text-base align-text-bottom" />
            {{ t('settings.generalSettings.exportImport.importBtn') }}
            <input type="file" accept=".json" class="hidden" @change="handleImportFile">
          </label>
        </div>

        <!-- Import preview -->
        <div v-if="importStatus === 'preview' && importPreview" class="mt-4 border border-amber-200 rounded-lg bg-amber-50 p-4">
          <p class="text-sm font-medium text-amber-800 mb-2">
            {{ t('settings.generalSettings.exportImport.reviewImport', { count: Object.keys(importPreview.settings).length }) }}
          </p>
          <p v-if="importPreview.exported_at" class="text-xs text-amber-600 mb-3">
            {{ t('settings.generalSettings.exportImport.exportedOn') }} {{ new Date(importPreview.exported_at).toLocaleDateString() }}
          </p>
          <div class="max-h-48 overflow-y-auto mb-3 rounded bg-admin-surface border border-amber-100">
            <table class="w-full text-xs">
              <thead class="sticky top-0 bg-admin-surface">
                <tr>
                  <th class="text-left px-2 py-1 text-admin-muted font-medium">{{ t('settings.generalSettings.exportImport.tableKey') }}</th>
                  <th class="text-left px-2 py-1 text-admin-muted font-medium">{{ t('settings.generalSettings.exportImport.tableValue') }}</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="(value, key) in importPreview.settings" :key="key" class="border-t border-admin-border">
                  <td class="px-2 py-1 font-mono text-admin-muted">{{ key }}</td>
                  <td class="px-2 py-1 text-admin-fg truncate max-w-xs">{{ value || t('settings.generalSettings.exportImport.emptyValue') }}</td>
                </tr>
              </tbody>
            </table>
          </div>
          <div class="flex gap-2">
            <button class="btn-primary" :disabled="importing" @click="confirmImport">
              {{ importing ? t('settings.generalSettings.exportImport.importing') : t('settings.generalSettings.exportImport.confirmImport') }}
            </button>
            <button class="btn-secondary" :disabled="importing" @click="cancelImport">{{ t('settings.generalSettings.exportImport.cancel') }}</button>
          </div>
        </div>
      </SectionCard>
    </div>
  </template>
</template>
