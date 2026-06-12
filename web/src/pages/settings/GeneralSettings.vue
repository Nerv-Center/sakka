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
import SearchSelect from '@/components/ui/SearchSelect.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import { toErrorMessage } from '@/utils/error'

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
  <LoadingPlaceholder v-if="loading" text="Loading settings..." />

  <template v-else>
    <div class="max-w-xl">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <SectionCard title="Site Identity">
        <div class="space-y-3.5">
          <FormField label="Site Title">
            <input v-model="title" type="text" class="input-base">
          </FormField>

          <FormField label="Base URL" hint="Used for absolute links in feeds, sitemaps, and social cards">
            <input
              v-model="baseUrl"
              type="text"
              placeholder="https://example.com"
              class="input-base font-mono"
            >
          </FormField>

          <FormField label="Site Description" hint="Recommended: under 160 characters. Used in RSS feeds and meta description.">
            <div class="relative">
              <textarea
                v-model="description"
                rows="2"
                placeholder="A short tagline or description for your site. Appears in feeds and meta tags."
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

      <SectionCard title="Language" class="mt-5">
        <div class="space-y-3.5">
          <div class="flex gap-4">
            <div class="flex-1">
              <FormField label="Site Language" hint="Sets the locale for dates, numbers, and formatting on the public site">
                <SearchSelect v-model="siteLocale" :options="LOCALE_OPTIONS" placeholder="Auto (browser default)" />
              </FormField>
            </div>
            <div class="flex-1">
              <FormField label="Date Style" hint="How dates appear on posts and in the archive">
                <SearchSelect v-model="siteDateFormat" :options="DATE_FORMAT_OPTIONS" />
              </FormField>
            </div>
          </div>
        </div>
      </SectionCard>

      <SectionCard title="Registration" class="mt-5">
        <div class="space-y-3.5">
          <div class="flex items-center justify-between">
            <div>
              <div class="text-sm text-admin-fg">Open registration</div>
              <p class="text-xs text-admin-muted mt-0.5">
                Allow anyone to create an account. When off, new users join by invitation only.
              </p>
            </div>
            <ToggleSwitch v-model="registrationOpen" />
          </div>

          <div class="flex gap-4">
            <div class="flex-1">
              <FormField label="Default Role" hint="Role granted to newly registered users">
                <select v-model="defaultRole" class="input-base">
                  <option value="author">Author</option>
                  <option value="editor">Editor</option>
                  <option value="admin">Admin</option>
                </select>
              </FormField>
            </div>
            <div class="flex-1">
              <FormField label="Invite Lifetime (hours)" hint="How long invitation links stay valid">
                <input v-model.number="inviteTtlHours" type="number" min="1" class="input-base">
              </FormField>
            </div>
          </div>
        </div>
      </SectionCard>

      <SectionCard title="Export & Import" class="mt-5">
        <p class="text-xs text-admin-muted -mt-3 mb-3">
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
          <div class="max-h-48 overflow-y-auto mb-3 rounded bg-admin-surface border border-amber-100">
            <table class="w-full text-xs">
              <thead class="sticky top-0 bg-admin-surface">
                <tr>
                  <th class="text-left px-2 py-1 text-admin-muted font-medium">Key</th>
                  <th class="text-left px-2 py-1 text-admin-muted font-medium">Value</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="(value, key) in importPreview.settings" :key="key" class="border-t border-admin-border">
                  <td class="px-2 py-1 font-mono text-admin-muted">{{ key }}</td>
                  <td class="px-2 py-1 text-admin-fg truncate max-w-xs">{{ value || '(empty)' }}</td>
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
