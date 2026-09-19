<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { getInstanceSettings } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { INSTANCE_SCOPE } from '@/settings/scope'
import SettingRow from '@/components/settings/SettingRow.vue'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import SegmentedControl from '@/components/ui/SegmentedControl.vue'

const { t } = useI18n()

const values = ref<Record<string, unknown>>({})
const error = ref('')

const LOGO_SIZE_OPTIONS = computed(() => [
  { value: 'small', label: t('settings.fields.header.logo_size.options.small') },
  { value: 'medium', label: t('settings.fields.header.logo_size.options.medium') },
  { value: 'large', label: t('settings.fields.header.logo_size.options.large') },
  { value: '', label: t('settings.fields.header.logo_size.options.none') },
])

async function loadSettings() {
  const scope = await getInstanceSettings()
  values.value = (scope.values ?? {}) as Record<string, unknown>
}

const { loading } = usePageLoad(loadSettings, error)
</script>

<template>
  <LoadingPlaceholder v-if="loading" :text="t('settings.brandingSettings.loadingSettings')" />

  <template v-else>
    <div class="max-w-3xl">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <SectionCard :title="t('settings.brandingSettings.identity.title')" :subtitle="t('settings.brandingSettings.identity.subtitle')">
        <SettingRow key-name="header.logo_url" :scope="INSTANCE_SCOPE" :initial-value="values['header.logo_url']" format="mono" rebuild />
        <SettingRow key-name="header.logo_position" :scope="INSTANCE_SCOPE" :initial-value="values['header.logo_position']" rebuild />
        <SettingRow key-name="header.logo_size" :scope="INSTANCE_SCOPE" :initial-value="values['header.logo_size']" commit-mode="atomic" rebuild>
          <template #default="{ value, commit, disabled, controlAttrs }">
            <SegmentedControl :model-value="String(value ?? '')" :options="LOGO_SIZE_OPTIONS" :disabled="disabled" v-bind="controlAttrs" @update:model-value="commit($event)" />
          </template>
        </SettingRow>
        <SettingRow key-name="header.show_title" :scope="INSTANCE_SCOPE" :initial-value="values['header.show_title']" rebuild />
        <SettingRow key-name="site.footer_text" :scope="INSTANCE_SCOPE" :initial-value="values['site.footer_text']" rebuild />
        <SettingRow key-name="site.admin_bar_style" :scope="INSTANCE_SCOPE" :initial-value="values['site.admin_bar_style']" rebuild />
      </SectionCard>

      <SectionCard
        :title="t('settings.brandingSettings.siteTools.title')"
        class="mt-5"
        divided
      >
        <div data-setting-id="nav-links" class="flex items-center justify-between gap-3 py-2.5 first:pt-0 last:pb-0">
          <div>
            <div class="text-sm text-admin-fg">{{ t('settings.brandingSettings.siteTools.navLinksLabel') }}</div>
            <p class="text-xs text-admin-muted mt-0.5">{{ t('settings.brandingSettings.siteTools.navLinksWhere') }}</p>
          </div>
          <RouterLink to="/admin/portal" class="shrink-0 inline-flex items-center gap-1 text-xs text-admin-accent hover:underline">
            {{ t('settings.brandingSettings.siteTools.navLinksOpen') }}
            <span class="i-carbon-launch text-xs"></span>
          </RouterLink>
        </div>
        <div data-setting-id="custom-snippets" class="flex items-center justify-between gap-3 py-2.5 first:pt-0 last:pb-0">
          <div>
            <div class="text-sm text-admin-fg">{{ t('settings.brandingSettings.siteTools.snippetsLabel') }}</div>
            <p class="text-xs text-admin-muted mt-0.5">{{ t('settings.brandingSettings.siteTools.snippetsWhere') }}</p>
          </div>
          <RouterLink to="/admin/snippets" class="shrink-0 inline-flex items-center gap-1 text-xs text-admin-accent hover:underline">
            {{ t('settings.brandingSettings.siteTools.snippetsOpen') }}
            <span class="i-carbon-launch text-xs"></span>
          </RouterLink>
        </div>
      </SectionCard>
    </div>
  </template>
</template>
