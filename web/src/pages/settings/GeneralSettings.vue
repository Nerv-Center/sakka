<script setup lang="ts">
import { ref, computed } from 'vue'
import { getSettings, updateSettings, triggerBuild, exportSettings, importSettings } from '../../api/client'
import type { SettingsExport } from '../../api/client'
import { useSaveState } from '../../composables/useSaveState'
import { usePageLoad } from '../../composables/usePageLoad'
import { useFormSnapshot } from '../../composables/useFormSnapshot'
import { useLocale, LOCALE_OPTIONS, DATE_FORMAT_OPTIONS } from '../../composables/useLocale'
import ErrorBanner from '../../components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '../../components/ui/LoadingPlaceholder.vue'
import FormField from '../../components/ui/FormField.vue'
import SectionCard from '../../components/ui/SectionCard.vue'
import SearchSelect from '../../components/SearchSelect.vue'
import { LICENSE_OPTIONS } from '../../data/licenses'

const title = ref('')
const baseUrl = ref('')
const description = ref('')
const defaultTheme = ref('')
const postsPerPage = ref(10)
const siteLocale = ref('')
const siteDateFormat = ref('short')
const defaultLicense = ref('')
const adminBarStyle = ref('floating')
const themes = ref<string[]>([])

const licenseDescription = computed(() => {
  const opt = LICENSE_OPTIONS.find(o => o.slug === defaultLicense.value)
  return opt?.desc ?? ''
})

const { saving, saveStatus, error, save } = useSaveState()
const { setLocale, setDateFormat } = useLocale()
const { isDirty, takeSnapshot } = useFormSnapshot(() => [
  title.value, baseUrl.value, description.value, defaultTheme.value,
  postsPerPage.value, siteLocale.value, siteDateFormat.value, defaultLicense.value,
  adminBarStyle.value,
])

const { loading } = usePageLoad(async () => {
  const settings = await getSettings()
  title.value = settings.config.title
  baseUrl.value = settings.config.base_url
  description.value = settings.config.description ?? ''
  defaultTheme.value = settings.config.default_theme ?? ''
  postsPerPage.value = settings.config.posts_per_page ?? 10
  siteLocale.value = settings.config.locale ?? ''
  siteDateFormat.value = settings.config.date_format ?? 'short'
  defaultLicense.value = settings.config.default_license ?? ''
  adminBarStyle.value = settings.runtime_settings?.['site.admin_bar_style'] || 'floating'
  themes.value = settings.themes
  setLocale(siteLocale.value)
  setDateFormat(siteDateFormat.value)
  takeSnapshot()
}, error)

const themeOptions = computed(() => [
  { name: 'Default', slug: '' },
  ...themes.value
    .filter(t => t.toLowerCase() !== 'default')
    .map(t => ({ name: t, slug: t })),
])

// --- Export / Import ---
const exporting = ref(false)
const importing = ref(false)
const importPreview = ref<SettingsExport | null>(null)
const importStatus = ref<'idle' | 'preview' | 'done'>('idle')
const importCount = ref(0)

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
  } catch (e: any) {
    error.value = e.message || 'Export failed'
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
    const result = await importSettings({
      version: importPreview.value.version,
      settings: importPreview.value.settings,
    })
    importCount.value = result.imported
    importStatus.value = 'done'
    importPreview.value = null
    // Reload page data to reflect changes
    window.location.reload()
  } catch (e: any) {
    error.value = e.message || 'Import failed'
  } finally {
    importing.value = false
  }
}

function cancelImport() {
  importPreview.value = null
  importStatus.value = 'idle'
}

function saveSettings() {
  save(async () => {
    await updateSettings({
      title: title.value,
      base_url: baseUrl.value,
      description: description.value || undefined,
      default_theme: defaultTheme.value || undefined,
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
  })
}
</script>

<template>
  <LoadingPlaceholder v-if="loading" text="Loading settings..." />

  <template v-else>
    <div class="max-w-xl">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <SectionCard title="Site Settings">
        <div class="space-y-3.5">
          <FormField label="Site Title">
            <input v-model="title" type="text" class="input-base">
          </FormField>

          <FormField label="Base URL" hint="Used for generating absolute URLs in feeds and sitemaps">
            <input
              v-model="baseUrl"
              type="text"
              placeholder="https://example.com"
              class="input-base font-mono"
            >
          </FormField>

          <FormField label="Description">
            <textarea
              v-model="description"
              rows="2"
              class="input-base resize-y"
            ></textarea>
          </FormField>

          <div class="flex gap-4">
            <div class="flex-1">
              <FormField label="Theme">
                <SearchSelect v-model="defaultTheme" :options="themeOptions" placeholder="Default" />
              </FormField>
            </div>
            <div class="w-32">
              <FormField label="Posts Per Page">
                <input
                  v-model.number="postsPerPage"
                  type="number"
                  min="1"
                  max="100"
                  class="input-base"
                >
              </FormField>
            </div>
          </div>

          <div class="flex gap-4">
            <div class="flex-1">
              <FormField label="Locale" hint="Language and region for dates">
                <SearchSelect v-model="siteLocale" :options="LOCALE_OPTIONS" placeholder="Auto (browser default)" />
              </FormField>
            </div>
            <div class="flex-1">
              <FormField label="Date Format" hint="Text (Feb 19) or numeric (2/19)">
                <SearchSelect v-model="siteDateFormat" :options="DATE_FORMAT_OPTIONS" />
              </FormField>
            </div>
          </div>

          <FormField label="Default License" hint="Applied to all posts unless overridden per-post in the editor">
            <SearchSelect v-model="defaultLicense" :options="LICENSE_OPTIONS" secondary-key="desc" placeholder="None" />
            <p v-if="licenseDescription" class="text-[10px] text-gray-400 mt-1">{{ licenseDescription }}</p>
          </FormField>

          <FormField label="Admin Bar Style" hint="Controls how the admin toolbar appears on reader pages when logged in">
            <select v-model="adminBarStyle" class="input-base">
              <option value="floating">Floating button — merges with reader settings</option>
              <option value="strip">Top strip — WordPress-style bar</option>
            </select>
          </FormField>
        </div>
      </SectionCard>

      <div class="mt-4 flex items-center gap-3">
        <button class="btn-primary" :disabled="loading || !isDirty || saving" @click="saveSettings">
          {{ saving ? 'Saving...' : 'Save' }}
        </button>
        <span v-if="saveStatus === 'saved'" class="text-sm text-emerald-600">Saved</span>
      </div>

      <SectionCard title="Export & Import" class="mt-6">
        <p class="text-sm text-gray-500 mb-3">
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
