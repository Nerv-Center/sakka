<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { getSettings, getInstanceSettings } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { INSTANCE_SCOPE } from '@/settings/scope'
import { toErrorMessage } from '@/utils/error'
import SettingRow from '@/components/settings/SettingRow.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'

const { t } = useI18n()
const values = ref<Record<string, unknown> | null>(null)
const themes = ref<string[]>([])
const footerEnabled = ref(true)
const error = ref('')
const BUILTIN_THEME = 'vanilla-base'

function themeSlug(value: unknown): string {
  return typeof value === 'string' && value && value !== 'default' ? value : BUILTIN_THEME
}

async function loadSettings() {
  error.value = ''
  values.value = null
  const [scope, settings] = await Promise.all([getInstanceSettings(), getSettings()])
  const stored = scope.values as Record<string, unknown>
  // The scoped API returns raw overrides, including an empty seeded count.
  // Resolve display defaults without writing them merely by opening the page.
  values.value = {
    ...stored,
    'site.default_theme': themeSlug(stored['site.default_theme'] || settings.config?.default_theme),
    'site.homepage_theme': stored['site.homepage_theme'] ?? '',
    'site.posts_per_page': typeof stored['site.posts_per_page'] === 'number' ? stored['site.posts_per_page'] : (settings.config?.posts_per_page ?? 10),
    'site.show_license_footer': stored['site.show_license_footer'] ?? settings.config?.show_license_footer ?? true,
    'site.show_license_badge': stored['site.show_license_badge'] ?? settings.config?.show_license_badge ?? true,
  }
  themes.value = settings.themes
  footerEnabled.value = values.value['site.show_license_footer'] === true
}

const { loading } = usePageLoad(loadSettings, error)
async function _handleReload() {
  loading.value = true
  try { await loadSettings() } catch (cause) { error.value = toErrorMessage(cause, t('settings.appearanceSettings.loadError')) }
  finally { loading.value = false }
}

const themeOptions = computed(() => {
  const slugs = new Set([BUILTIN_THEME, ...themes.value])
  // Preserve a stored choice even when its theme is temporarily unavailable.
  for (const key of ['site.default_theme', 'site.homepage_theme']) {
    const slug = values.value?.[key]
    if (typeof slug === 'string' && slug) slugs.add(slug)
  }
  return [...slugs].map(slug => ({
    slug,
    name: slug === BUILTIN_THEME ? t('settings.appearanceSettings.builtInTheme') : slug,
  }))
})
const homepageThemeOptions = computed(() => [
  { name: t('settings.contentSettings.themes.sameAsSiteTheme'), slug: '' },
  ...themeOptions.value,
])
</script>

<template>
  <LoadingPlaceholder v-if="loading" :text="t('settings.contentSettings.loadingSettings')" />
  <div v-else class="appearance-settings max-w-3xl" data-testid="appearance-settings">
    <div v-if="error">
      <ErrorBanner role="alert" :message="error" :dismissible="false" />
      <button class="btn-secondary" data-testid="appearance-load-retry" @click="_handleReload">{{ t('settings.row.retry') }}</button>
    </div>
    <template v-if="values">
      <SectionCard :title="t('settings.contentSettings.themes.title')" :subtitle="t('settings.appearanceSettings.themeScope')">
        <div class="theme-fields">
          <SettingRow key-name="site.default_theme" :scope="INSTANCE_SCOPE" :initial-value="values['site.default_theme']" layout="stacked" commit-mode="atomic" undoable rebuild>
            <template #default="{ value, commit, disabled, controlAttrs }">
              <SearchSelect :model-value="String(value)" :options="themeOptions" :disabled="disabled" :clearable="false" size="lg" full-width v-bind="controlAttrs" @update:model-value="commit($event as string)" />
            </template>
          </SettingRow>
          <SettingRow key-name="site.homepage_theme" :scope="INSTANCE_SCOPE" :initial-value="values['site.homepage_theme']" layout="stacked" commit-mode="atomic" undoable rebuild>
            <template #default="{ value, commit, disabled, controlAttrs }">
              <SearchSelect :model-value="String(value ?? '')" :options="homepageThemeOptions" :disabled="disabled" :clearable="false" size="lg" full-width v-bind="controlAttrs" @update:model-value="commit($event as string)" />
            </template>
          </SettingRow>
        </div>
      </SectionCard>

      <SectionCard :title="t('settings.appearanceSettings.blogTitle')" class="mt-5">
        <SettingRow key-name="site.posts_per_page" :scope="INSTANCE_SCOPE" :initial-value="values['site.posts_per_page']" :numeric-min="1" :numeric-max="100" layout="stacked" undoable rebuild />
      </SectionCard>

      <SectionCard :title="t('settings.appearanceSettings.licenseTitle')" class="mt-5">
        <SettingRow class="license-row" key-name="site.show_license_footer" :scope="INSTANCE_SCOPE" :initial-value="values['site.show_license_footer']" undoable rebuild @committed="footerEnabled = $event === true" />
        <div class="badge-setting">
          <SettingRow class="license-row" key-name="site.show_license_badge" :scope="INSTANCE_SCOPE" :initial-value="values['site.show_license_badge']" :disabled="!footerEnabled" :disabled-reason="!footerEnabled ? t('settings.fields.site.show_license_badge.needsFooter') : undefined" undoable rebuild />
        </div>
      </SectionCard>
    </template>
  </div>
</template>

<style scoped>
.appearance-settings { container: appearance / inline-size; }
.appearance-settings :deep(.setting-row) { padding-block: .75rem; }
.theme-fields { display: grid; gap: .25rem 1.5rem; align-items: start; }
.appearance-settings :deep(.select-trigger) { min-height: 2.75rem; }
.appearance-settings :deep(.num-stepper) { width: min(100%, 15rem); }
.appearance-settings :deep(.num-stepper .group) { width: 100%; min-height: 2.75rem; }
.appearance-settings :deep(.num-stepper .group button) { width: 2.75rem; flex: 0 0 2.75rem; }
.appearance-settings :deep(.num-stepper .val) { width: 0; min-width: 2.5rem; flex: 1; font-size: .875rem; }
.appearance-settings :deep(.license-row) { grid-template-columns: minmax(0, 1fr) auto; column-gap: 1rem; }
.appearance-settings :deep(.license-row > :first-child) { grid-column: 1; }
.appearance-settings :deep(.license-row .setting-row__control) { grid-column: 2; width: auto; margin-top: 0; }
.badge-setting { margin: .5rem 0 0 .25rem; padding-left: 1rem; border-left: 2px solid var(--admin-border); }
@container appearance (min-width: 42rem) {
  .theme-fields { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); }
  .theme-fields :deep(.setting-row) { border-top: 0; }
}
</style>
