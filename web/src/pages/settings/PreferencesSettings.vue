<script setup lang="ts">
import { ref, computed } from 'vue'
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
import SearchSelect from '@/components/SearchSelect.vue'
import { LICENSE_OPTIONS } from '@/data/licenses'
import { toErrorMessage } from '@/utils/error'

const postsPerPage = ref(10)
const siteLocale = ref('')
const siteDateFormat = ref('short')
const defaultLicense = ref('')
const adminBarStyle = ref('floating')

const licenseDescription = computed(() => {
  const opt = LICENSE_OPTIONS.find(o => o.slug === defaultLicense.value)
  return opt?.desc ?? ''
})

const error = ref('')
const { setLocale, setDateFormat } = useLocale()
const { isDirty, takeSnapshot } = useFormSnapshot(() => [
  postsPerPage.value, siteLocale.value, siteDateFormat.value,
  defaultLicense.value, adminBarStyle.value,
])

async function loadSettings() {
  const settings = await getSettings()
  postsPerPage.value = settings.config.posts_per_page ?? 10
  siteLocale.value = settings.config.locale ?? ''
  siteDateFormat.value = settings.config.date_format ?? 'short'
  defaultLicense.value = settings.config.default_license ?? ''
  adminBarStyle.value = settings.runtime_settings?.['site.admin_bar_style'] || 'floating'
  setLocale(siteLocale.value)
  setDateFormat(siteDateFormat.value)
  takeSnapshot()
}

useSettingsSave(isDirty, saveSettings, loadSettings)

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
        error.value = 'Invalid settings file — missing version or settings'
        return
      }
      importPreview.value = data
      importStatus.value = 'preview'
    } catch {
      error.value = 'Invalid JSON file'
    }
  }
  reader.readAsText(file)
}

async function confirmImport() {
  if (!importPreview.value) return
  importing.value = true
  try {
    await importSettings({
      version: importPreview.value.version,
      settings: importPreview.value.settings,
    })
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
    posts_per_page: postsPerPage.value,
    locale: siteLocale.value || undefined,
    date_format: siteDateFormat.value === 'short' ? undefined : siteDateFormat.value,
    default_license: defaultLicense.value || undefined,
    admin_bar_style: adminBarStyle.value,
  })
  await triggerBuild()
  setLocale(siteLocale.value)
  setDateFormat(siteDateFormat.value)
  takeSnapshot()
}
</script>

<template>
  <LoadingPlaceholder v-if="loading" text="Loading settings..." />

  <template v-else>
    <div class="max-w-xl">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <SectionCard title="Display">
        <div class="space-y-3.5">
          <div class="flex gap-4">
            <div class="flex-1">
              <FormField label="Language & Region" hint="Sets the locale for dates, numbers, and formatting across the site">
                <SearchSelect v-model="siteLocale" :options="LOCALE_OPTIONS" placeholder="Auto (browser default)" />
              </FormField>
            </div>
            <div class="flex-1">
              <FormField label="Date Style" hint="How dates appear on posts and in the archive">
                <SearchSelect v-model="siteDateFormat" :options="DATE_FORMAT_OPTIONS" />
              </FormField>
            </div>
          </div>

          <FormField label="Admin Toolbar" hint="How the admin bar appears when you browse your site while logged in">
            <select v-model="adminBarStyle" class="input-base">
              <option value="floating">Floating button — compact overlay with reader controls</option>
              <option value="strip">Top strip — fixed bar like WordPress</option>
            </select>
          </FormField>
        </div>
      </SectionCard>

      <SectionCard title="Content Defaults" class="mt-5">
        <p class="text-xs text-gray-400 -mt-3 mb-4">Default settings applied to new posts. Can be overridden per-post in the editor.</p>
        <div class="space-y-3.5">
          <div class="flex gap-4">
            <div class="w-36">
              <FormField label="Blog Posts Per Page" hint="Posts shown per page on the public blog index">
                <input
                  v-model.number="postsPerPage"
                  type="number"
                  min="1"
                  max="100"
                  class="input-base"
                >
              </FormField>
            </div>
            <div class="flex-1">
              <FormField label="Default License" hint="Copyright license shown on posts unless overridden">
                <SearchSelect v-model="defaultLicense" :options="LICENSE_OPTIONS" secondary-key="desc" placeholder="None" />
                <p v-if="licenseDescription" class="text-[10px] text-gray-400 mt-1">{{ licenseDescription }}</p>
              </FormField>
            </div>
          </div>
        </div>
      </SectionCard>

      <SectionCard title="Export & Import" class="mt-5">
        <p class="text-xs text-gray-400 -mt-3 mb-3">
          Back up or restore all site settings (layout, components, home sections, preferences).
          Does not include users, sessions, or credentials.
        </p>
        <div class="flex gap-3 items-start">
          <button class="btn-secondary" :disabled="exporting" @click="handleExport">
            <div class="i-carbon-export inline-block mr-1 text-base align-text-bottom" />
            {{ exporting ? 'Exporting...' : 'Export Settings' }}
          </button>

          <label class="btn-secondary cursor-pointer inline-flex items-center">
            <div class="i-carbon-upload inline-block mr-1 text-base align-text-bottom" />
            Import Settings
            <input type="file" accept=".json" class="hidden" @change="handleImportFile">
          </label>
        </div>

        <!-- Import preview -->
        <div v-if="importStatus === 'preview' && importPreview" class="mt-4 border border-amber-200 rounded-lg bg-amber-50 p-4">
          <p class="text-sm font-medium text-amber-800 mb-2">
            Review import — {{ Object.keys(importPreview.settings).length }} settings will be overwritten
          </p>
          <p v-if="importPreview.exported_at" class="text-xs text-amber-600 mb-3">
            Exported on {{ new Date(importPreview.exported_at).toLocaleDateString() }}
          </p>
          <div class="max-h-48 overflow-y-auto mb-3 rounded bg-white border border-amber-100">
            <table class="w-full text-xs">
              <thead class="sticky top-0 bg-gray-50">
                <tr>
                  <th class="text-left px-2 py-1 text-gray-500 font-medium">Key</th>
                  <th class="text-left px-2 py-1 text-gray-500 font-medium">Value</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="(value, key) in importPreview.settings" :key="key" class="border-t border-gray-100">
                  <td class="px-2 py-1 font-mono text-gray-600">{{ key }}</td>
                  <td class="px-2 py-1 text-gray-800 truncate max-w-xs">{{ value || '(empty)' }}</td>
                </tr>
              </tbody>
            </table>
          </div>
          <div class="flex gap-2">
            <button class="btn-primary" :disabled="importing" @click="confirmImport">
              {{ importing ? 'Importing...' : 'Confirm Import' }}
            </button>
            <button class="btn-secondary" :disabled="importing" @click="cancelImport">Cancel</button>
          </div>
        </div>
      </SectionCard>
    </div>
  </template>
</template>
