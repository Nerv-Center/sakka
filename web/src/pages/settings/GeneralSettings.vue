<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { getSettings, updateSettings, triggerBuild, exportSettings, importSettings } from '@/api/client'
import type { SettingsExport } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { useSettingsSave } from '@/composables/useSettingsSave'
import { useLocale, LOCALE_OPTIONS, DATE_FORMAT_OPTIONS } from '@/composables/useLocale'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import FormField from '@/components/ui/FormField.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import NumberStepper from '@/components/ui/NumberStepper.vue'
import Badge from '@/components/ui/Badge.vue'
import { toErrorMessage } from '@/utils/error'

const { t } = useI18n()

const title = ref('')
const baseUrl = ref('')
const description = ref('')
const siteLocale = ref('')
const siteDateFormat = ref('short')
// Registration policy (admin-only runtime settings; backend defaults:
// closed / author / 72 h)
const registrationOpen = ref(false)
const defaultRole = ref('author')
const inviteTtlHours = ref(72)
const error = ref('')
const { setLocale, setDateFormat } = useLocale()
const { isDirty, takeSnapshot } = useFormSnapshot(() => [
  title.value, baseUrl.value, description.value,
  siteLocale.value, siteDateFormat.value,
  registrationOpen.value, defaultRole.value, inviteTtlHours.value,
])

async function loadSettings() {
  const settings = await getSettings()
  title.value = settings.config.title
  baseUrl.value = settings.config.base_url
  description.value = settings.config.description ?? ''
  siteLocale.value = settings.config.locale ?? ''
  siteDateFormat.value = settings.config.date_format ?? 'short'
  const rt = settings.runtime_settings ?? {}
  registrationOpen.value = rt['registration_open'] === 'true'
  defaultRole.value = rt['default_role'] ?? 'author'
  inviteTtlHours.value = Number(rt['invite_ttl_hours'] ?? 72) || 72
  setLocale(siteLocale.value)
  setDateFormat(siteDateFormat.value)
  takeSnapshot()
}

useSettingsSave(isDirty, saveSettings, loadSettings)

const { loading } = usePageLoad(loadSettings, error)

const descLength = computed(() => description.value.length)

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
    window.location.reload()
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

async function saveSettings() {
  await updateSettings({
    title: title.value,
    base_url: baseUrl.value,
    description: description.value || undefined,
    locale: siteLocale.value || undefined,
    date_format: siteDateFormat.value === 'short' ? undefined : siteDateFormat.value,
    registration_open: registrationOpen.value,
    default_role: defaultRole.value,
    invite_ttl_hours: Math.max(1, Math.round(inviteTtlHours.value)),
  })
  await triggerBuild()
  setLocale(siteLocale.value)
  setDateFormat(siteDateFormat.value)
  takeSnapshot()
}
</script>

<template>
  <LoadingPlaceholder v-if="loading" :text="t('settings.generalSettings.loadingSettings')" />

  <template v-else>
    <div class="max-w-xl">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <SectionCard :title="t('settings.generalSettings.identity.title')">
        <div class="space-y-3.5">
          <FormField data-setting-id="site-title" :label="t('settings.generalSettings.identity.siteTitleLabel')">
            <input v-model="title" type="text" class="input-base">
          </FormField>

          <FormField data-setting-id="base-url" :label="t('settings.generalSettings.identity.baseUrlLabel')" :hint="t('settings.generalSettings.identity.baseUrlHint')">
            <template #labelSuffix>
              <Badge variant="warning" size="xs">{{ t('settings.restartBadge') }}</Badge>
            </template>
            <input
              v-model="baseUrl"
              type="text"
              :placeholder="t('settings.generalSettings.identity.baseUrlPlaceholder')"
              class="input-base font-mono"
            >
          </FormField>

          <FormField data-setting-id="site-description" :label="t('settings.generalSettings.identity.descriptionLabel')" :hint="t('settings.generalSettings.identity.descriptionHint')">
            <div class="relative">
              <textarea
                v-model="description"
                rows="2"
                :placeholder="t('settings.generalSettings.identity.descriptionPlaceholder')"
                class="input-base resize-y pb-6!"
              ></textarea>
              <span
                class="absolute bottom-1.5 right-2.5 text-[10px]"
                :class="descLength > 160 ? 'text-orange-400' : 'text-admin-muted'"
              >{{ descLength }} / 160</span>
            </div>
          </FormField>
        </div>
      </SectionCard>

      <SectionCard :title="t('settings.generalSettings.language.title')" class="mt-5">
        <div class="space-y-3.5">
          <div class="flex gap-4">
            <div class="flex-1">
              <FormField data-setting-id="site-language" :label="t('settings.generalSettings.language.siteLanguageLabel')" :hint="t('settings.generalSettings.language.siteLanguageHint')">
                <SearchSelect v-model="siteLocale" :options="LOCALE_OPTIONS" :placeholder="t('settings.generalSettings.language.autoPlaceholder')" />
              </FormField>
            </div>
            <div class="flex-1">
              <FormField data-setting-id="date-style" :label="t('settings.generalSettings.language.dateStyleLabel')" :hint="t('settings.generalSettings.language.dateStyleHint')">
                <SearchSelect v-model="siteDateFormat" :options="DATE_FORMAT_OPTIONS" />
              </FormField>
            </div>
          </div>
        </div>
      </SectionCard>

      <SectionCard :title="t('settings.generalSettings.registration.title')" class="mt-5">
        <div class="space-y-3.5">
          <div class="flex items-center justify-between" data-setting-id="registration-open">
            <div>
              <div class="text-sm text-admin-fg">{{ t('settings.generalSettings.registration.openLabel') }}</div>
              <p class="text-xs text-admin-muted mt-0.5">
                {{ t('settings.generalSettings.registration.openHint') }}
              </p>
            </div>
            <ToggleSwitch v-model="registrationOpen" :aria-label="t('settings.generalSettings.registration.openLabel')" />
          </div>

          <div class="flex gap-4">
            <div class="flex-1">
              <FormField data-setting-id="default-role" :label="t('settings.generalSettings.registration.defaultRoleLabel')" :hint="t('settings.generalSettings.registration.defaultRoleHint')">
                <select v-model="defaultRole" class="input-base">
                  <option value="author">{{ t('settings.generalSettings.registration.roleAuthor') }}</option>
                  <option value="editor">{{ t('settings.generalSettings.registration.roleEditor') }}</option>
                  <option value="admin">{{ t('settings.generalSettings.registration.roleAdmin') }}</option>
                </select>
              </FormField>
            </div>
            <div class="flex-1">
              <FormField data-setting-id="invite-lifetime" :label="t('settings.generalSettings.registration.inviteLifetimeLabel')" :hint="t('settings.generalSettings.registration.inviteLifetimeHint')">
                <NumberStepper
                  :model-value="inviteTtlHours"
                  :min="1"
                  :max="8760"
                  @update:model-value="inviteTtlHours = $event ?? 1"
                />
              </FormField>
            </div>
          </div>
        </div>
      </SectionCard>

      <SectionCard data-setting-id="export-import" :title="t('settings.generalSettings.exportImport.title')" class="mt-5">
        <p class="text-xs text-admin-muted -mt-3 mb-3">
          {{ t('settings.generalSettings.exportImport.hint') }}
        </p>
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
