<script setup lang="ts">
import { ref, computed, watch, onMounted } from 'vue'
import { getSettings, updateSettings } from '../../api/client'
import { useSaveState } from '../../composables/useSaveState'
import { useLocale, LOCALE_OPTIONS, DATE_FORMAT_OPTIONS } from '../../composables/useLocale'
import ErrorBanner from '../../components/ui/ErrorBanner.vue'
import FormField from '../../components/ui/FormField.vue'
import SectionCard from '../../components/ui/SectionCard.vue'
import SearchSelect from '../../components/SearchSelect.vue'

const title = ref('')
const baseUrl = ref('')
const description = ref('')
const defaultTheme = ref('')
const postsPerPage = ref(10)
const siteLocale = ref('')
const siteDateFormat = ref('short')
const themes = ref<string[]>([])

const loading = ref(true)
const { saving, saveStatus, error, save } = useSaveState()
const { setLocale, setDateFormat } = useLocale()

// Dirty tracking: snapshot initial values after load
const snapshot = ref('')
function takeSnapshot() {
  snapshot.value = JSON.stringify([title.value, baseUrl.value, description.value, defaultTheme.value, postsPerPage.value, siteLocale.value, siteDateFormat.value])
}
const isDirty = computed(() => {
  if (!snapshot.value) return false
  return JSON.stringify([title.value, baseUrl.value, description.value, defaultTheme.value, postsPerPage.value, siteLocale.value, siteDateFormat.value]) !== snapshot.value
})

onMounted(async () => {
  try {
    const settings = await getSettings()
    title.value = settings.config.title
    baseUrl.value = settings.config.base_url
    description.value = settings.config.description ?? ''
    defaultTheme.value = settings.config.default_theme ?? ''
    postsPerPage.value = settings.config.posts_per_page ?? 10
    siteLocale.value = settings.config.locale ?? ''
    siteDateFormat.value = settings.config.date_format ?? 'short'
    themes.value = settings.themes
    setLocale(siteLocale.value)
    setDateFormat(siteDateFormat.value)
    takeSnapshot()
  } catch (e: any) {
    error.value = e.message || 'Failed to load settings'
  } finally {
    loading.value = false
  }
})

const themeOptions = computed(() => [
  { name: 'Default', slug: '' },
  ...themes.value
    .filter(t => t.toLowerCase() !== 'default')
    .map(t => ({ name: t, slug: t })),
])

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
    })
    setLocale(siteLocale.value)
    setDateFormat(siteDateFormat.value)
    takeSnapshot()
  })
}
</script>

<template>
  <div v-if="loading" class="text-sm text-gray-400 py-12 text-center">Loading settings...</div>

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
        </div>
      </SectionCard>

      <div class="mt-4 flex items-center gap-3">
        <button
          class="px-3 py-1.5 text-sm rounded-md bg-indigo-500 text-white hover:bg-indigo-600 transition-colors disabled:opacity-50"
          :disabled="saving || loading || !isDirty"
          @click="saveSettings"
        >
          {{ saving ? 'Saving...' : 'Save' }}
        </button>
        <span v-if="saveStatus === 'saved'" class="text-sm text-emerald-600">Saved</span>
      </div>
    </div>
  </template>
</template>
