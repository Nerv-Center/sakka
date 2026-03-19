<script setup lang="ts">
import { ref, computed } from 'vue'
import { getSettings, updateSettings, triggerBuild } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { useSettingsSave } from '@/composables/useSettingsSave'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import FormField from '@/components/ui/FormField.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import SearchSelect from '@/components/SearchSelect.vue'

const title = ref('')
const baseUrl = ref('')
const description = ref('')
const defaultTheme = ref('')
const homepageTheme = ref('')
const themes = ref<string[]>([])

const error = ref('')
const { isDirty, takeSnapshot } = useFormSnapshot(() => [
  title.value, baseUrl.value, description.value, defaultTheme.value, homepageTheme.value,
])

async function loadSettings() {
  const settings = await getSettings()
  title.value = settings.config.title
  baseUrl.value = settings.config.base_url
  description.value = settings.config.description ?? ''
  defaultTheme.value = settings.config.default_theme ?? ''
  homepageTheme.value = settings.runtime_settings['site.homepage_theme'] ?? ''
  themes.value = settings.themes
  takeSnapshot()
}

useSettingsSave(isDirty, saveSettings, loadSettings)

const { loading } = usePageLoad(loadSettings, error)

const themeOptions = computed(() => [
  { name: 'Default', slug: '' },
  ...themes.value
    .filter(t => t.toLowerCase() !== 'default')
    .map(t => ({ name: t, slug: t })),
])

const homepageThemeOptions = computed(() => [
  { name: 'Same as site theme', slug: '' },
  ...themes.value.map(t => ({ name: t, slug: t })),
])

const descLength = computed(() => description.value.length)

async function saveSettings() {
  await updateSettings({
    title: title.value,
    base_url: baseUrl.value,
    description: description.value || undefined,
    default_theme: defaultTheme.value || undefined,
    homepage_theme: homepageTheme.value || undefined,
  })
  await triggerBuild()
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
                :class="descLength > 160 ? 'text-orange-400' : 'text-gray-300'"
              >{{ descLength }} / 160</span>
            </div>
          </FormField>

          <div class="border-t border-gray-100 pt-3.5 space-y-3.5">
            <FormField label="Site Theme" hint="Default theme for content pages (posts, wikis, spaces).">
              <SearchSelect v-model="defaultTheme" :options="themeOptions" placeholder="Default" />
            </FormField>
            <FormField label="Homepage Theme" hint="Theme for the homepage. Falls back to site theme if unset.">
              <SearchSelect v-model="homepageTheme" :options="homepageThemeOptions" placeholder="Same as site theme" />
            </FormField>
          </div>
        </div>
      </SectionCard>
    </div>
  </template>
</template>
