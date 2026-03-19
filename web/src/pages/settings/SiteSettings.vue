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
const customCss = ref('')
const customJs = ref('')
const allowCustomJs = ref(false)
const themes = ref<string[]>([])

const error = ref('')
const { isDirty, takeSnapshot } = useFormSnapshot(() => [
  title.value, baseUrl.value, description.value, defaultTheme.value, homepageTheme.value, customCss.value, customJs.value,
])

async function loadSettings() {
  const settings = await getSettings()
  title.value = settings.config.title
  baseUrl.value = settings.config.base_url
  description.value = settings.config.description ?? ''
  defaultTheme.value = settings.config.default_theme ?? ''
  homepageTheme.value = settings.runtime_settings['site.homepage_theme'] ?? ''
  customCss.value = settings.runtime_settings['site.custom_css'] ?? ''
  customJs.value = settings.runtime_settings['site.custom_js'] ?? ''
  allowCustomJs.value = settings.config.allow_custom_js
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
    custom_css: customCss.value,
    custom_js: allowCustomJs.value ? customJs.value : undefined,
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

      <SectionCard title="Custom CSS" class="mt-4">
        <FormField label="CSS Overrides" hint="Appended to every theme's stylesheet after build. Use to tweak colors, spacing, or any CSS without editing the theme.">
          <textarea
            v-model="customCss"
            rows="8"
            placeholder=":root { --accent: #e63946; }"
            class="input-base font-mono text-[13px] leading-relaxed resize-y"
            spellcheck="false"
          ></textarea>
        </FormField>
      </SectionCard>

      <SectionCard v-if="allowCustomJs" title="Custom JavaScript" class="mt-4">
        <div class="px-3 py-2 mb-3 rounded text-xs bg-amber-50 text-amber-700 border border-amber-200 leading-relaxed">
          <strong>Warning:</strong> Custom JavaScript runs on every page of your site. Only paste code you trust.
          Malicious scripts can steal data, deface your site, or compromise visitors.
          This feature is disabled on hosted instances.
        </div>
        <FormField label="Custom JS" hint="Injected as a <script> on every page after build. Runs after theme.js and components.js.">
          <textarea
            v-model="customJs"
            rows="8"
            placeholder="// Your custom JavaScript here"
            class="input-base font-mono text-[13px] leading-relaxed resize-y"
            spellcheck="false"
          ></textarea>
        </FormField>
      </SectionCard>
    </div>
  </template>
</template>
