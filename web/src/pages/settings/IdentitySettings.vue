<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { getInstanceSettings } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useLocale, LOCALE_OPTIONS, DATE_FORMAT_OPTIONS, formatDateForLocale } from '@/composables/useLocale'
import { INSTANCE_SCOPE } from '@/settings/scope'
import { toErrorMessage } from '@/utils/error'
import SettingRow from '@/components/settings/SettingRow.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'

const { t } = useI18n()
const error = ref('')
const values = ref<Record<string, unknown> | null>(null)
const { locale, dateFormat, setLocale, setDateFormat } = useLocale()
const EXAMPLE_DATE = '2026-02-19'

async function load() {
  error.value = ''
  values.value = null
  const scope = await getInstanceSettings()
  values.value = scope.values as Record<string, unknown>
  setLocale(String(values.value['site.locale'] ?? ''))
  setDateFormat(String(values.value['site.date_format'] || 'short'))
}
const { loading } = usePageLoad(load, error)
async function _handleReload() {
  loading.value = true
  try { await load() } catch (cause) { error.value = toErrorMessage(cause, t('settings.identitySettings.loadError')) }
  finally { loading.value = false }
}

function dateExample(style: string): string {
  try { return formatDateForLocale(EXAMPLE_DATE, locale.value, style) }
  catch { return t('settings.identitySettings.previewUnavailable') }
}
const localeOptions = computed(() => {
  const options = LOCALE_OPTIONS.map(option => ({ ...option, name: option.slug ? option.name : t('settings.fields.site.locale.options.none') }))
  // The server accepts locales beyond the curated picker; keep those visible.
  if (locale.value && !options.some(option => option.slug === locale.value)) options.push({ slug: locale.value, name: locale.value })
  return options
})
const dateOptions = computed(() => DATE_FORMAT_OPTIONS.map(option => ({
  slug: option.slug, name: t(`settings.identitySettings.dateStyles.${option.slug}`), example: dateExample(option.slug),
})))
const effectiveLocale = computed(() => locale.value || Intl.DateTimeFormat().resolvedOptions().locale)
const formatExample = computed(() => dateExample(dateFormat.value))
</script>

<template>
  <LoadingPlaceholder v-if="loading" :text="t('settings.generalSettings.loadingSettings')" />
  <div v-else class="identity-settings max-w-3xl" data-testid="identity-settings">
    <div v-if="error">
      <ErrorBanner role="alert" :message="error" :dismissible="false" />
      <button class="btn-secondary" data-testid="identity-load-retry" @click="_handleReload">{{ t('settings.row.retry') }}</button>
    </div>
    <template v-if="values">
      <SectionCard :title="t('settings.identitySettings.detailsTitle')">
        <SettingRow key-name="site.title" :scope="INSTANCE_SCOPE" :initial-value="values['site.title']" layout="stacked" rebuild />
        <SettingRow key-name="site.description" :scope="INSTANCE_SCOPE" :initial-value="values['site.description']" layout="stacked" multiline :placeholder="t('settings.generalSettings.identity.descriptionPlaceholder')" rebuild />
      </SectionCard>

      <SectionCard :title="t('settings.identitySettings.formatTitle')" class="mt-5">
        <div class="format-fields">
          <SettingRow key-name="site.locale" :scope="INSTANCE_SCOPE" :initial-value="values['site.locale']" layout="stacked" commit-mode="atomic" undoable rebuild @committed="setLocale(String($event ?? ''))">
            <template #default="{ value, commit, disabled, controlAttrs }">
              <SearchSelect :model-value="String(value ?? '')" :options="localeOptions" :placeholder="t('settings.fields.site.locale.options.none')" :disabled="disabled" :clearable="false" size="lg" full-width v-bind="controlAttrs" @update:model-value="commit($event as string)" />
            </template>
          </SettingRow>
          <SettingRow key-name="site.date_format" :scope="INSTANCE_SCOPE" :initial-value="values['site.date_format']" layout="stacked" commit-mode="atomic" undoable rebuild @committed="setDateFormat(String($event || 'short'))">
            <template #default="{ value, commit, disabled, controlAttrs }">
              <SearchSelect :model-value="String(value || 'short')" :options="dateOptions" secondary-key="example" :disabled="disabled" :clearable="false" :searchable="false" size="lg" full-width v-bind="controlAttrs" @update:model-value="commit($event as string)" />
            </template>
          </SettingRow>
        </div>
        <div class="format-preview" data-testid="identity-format-preview">
          <div class="preview-heading"><span class="i-carbon-calendar" aria-hidden="true" /><span>{{ t('settings.identitySettings.exampleTitle') }}</span></div>
          <time :datetime="EXAMPLE_DATE" class="date-example" data-testid="identity-date-example" dir="auto">{{ formatExample }}</time>
          <p class="preview-note">{{ locale ? effectiveLocale : t('settings.identitySettings.autoExample', { locale: effectiveLocale }) }}</p>
        </div>
      </SectionCard>
    </template>
  </div>
</template>

<style scoped>
.identity-settings { container: identity / inline-size; }
.identity-settings :deep(.setting-row) { padding-block: .75rem; }
.identity-settings :deep(.select-trigger), .identity-settings :deep(input.input-base) { min-height: 2.75rem; }
.identity-settings :deep(textarea.input-base) { min-height: 6rem; }
.format-fields { display: grid; gap: .25rem 1.5rem; align-items: start; }
.format-preview { margin-top: .875rem; padding: 1rem; border: 1px solid var(--admin-border); border-radius: .5rem; background: var(--admin-bg); }
.preview-heading { display: flex; align-items: center; gap: .375rem; color: var(--admin-muted); font-size: .75rem; }
.date-example { display: block; margin-top: .375rem; color: var(--admin-fg); font-size: 1.375rem; line-height: 1.4; overflow-wrap: anywhere; }
.preview-note { margin-top: .375rem; font-size: .75rem; line-height: 1.5; color: var(--admin-muted); overflow-wrap: anywhere; }
@container identity (min-width: 42rem) {
  .format-fields { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); }
  .format-fields :deep(.setting-row) { border-top: 0; }
}
</style>
