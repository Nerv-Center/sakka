<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { getSettings, updateSettings, triggerBuild } from '@/api/client'
import { usePageLoad } from '@/composables/usePageLoad'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { useSettingsSave } from '@/composables/useSettingsSave'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import FormField from '@/components/ui/FormField.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import SegmentedControl from '@/components/ui/SegmentedControl.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'

const { t } = useI18n()

const logoUrl = ref('')
// Raw persisted values: '' is a real, distinct "unset" choice in the
// settings manifest's enum (header.logo_position/header.logo_size both
// allow "" alongside their named options) — not merely "never saved".
// SegmentedControl needs a visible third option for it, so the two
// computeds below map '' <-> 'none' for display only; the raw refs (what
// useFormSnapshot tracks and saveSettings sends) stay untouched.
const logoPosition = ref('')
const logoSize = ref('')
const showTitle = ref(true)
const footerText = ref('')
const adminBarStyle = ref('floating')
const error = ref('')

const logoPositionDisplay = computed<string>({
  get: () => logoPosition.value || 'none',
  set: (v: string) => { logoPosition.value = v === 'none' ? '' : v },
})
const logoSizeDisplay = computed<string>({
  get: () => logoSize.value || 'none',
  set: (v: string) => { logoSize.value = v === 'none' ? '' : v },
})

const LOGO_POSITION_OPTIONS = computed(() => [
  { value: 'left', label: t('settings.brandingSettings.identity.positionLeft') },
  { value: 'right', label: t('settings.brandingSettings.identity.positionRight') },
  { value: 'none', label: t('settings.brandingSettings.identity.positionDefault') },
])
const LOGO_SIZE_OPTIONS = computed(() => [
  { value: 'small', label: t('settings.brandingSettings.identity.sizeSmall') },
  { value: 'medium', label: t('settings.brandingSettings.identity.sizeMedium') },
  { value: 'large', label: t('settings.brandingSettings.identity.sizeLarge') },
  { value: 'none', label: t('settings.brandingSettings.identity.sizeDefault') },
])
const ADMIN_BAR_STYLE_OPTIONS = computed(() => [
  { value: 'floating', label: t('settings.brandingSettings.identity.adminBarStyleFloating') },
  { value: 'strip', label: t('settings.brandingSettings.identity.adminBarStyleStrip') },
])

const { isDirty, takeSnapshot } = useFormSnapshot(() => [
  logoUrl.value, logoPosition.value, logoSize.value, showTitle.value, footerText.value, adminBarStyle.value,
])

async function loadSettings() {
  const settings = await getSettings()
  const rt = settings.runtime_settings ?? {}
  logoUrl.value = rt['header.logo_url'] ?? ''
  logoPosition.value = rt['header.logo_position'] ?? ''
  logoSize.value = rt['header.logo_size'] ?? ''
  showTitle.value = rt['header.show_title'] !== 'false'
  footerText.value = rt['site.footer_text'] ?? ''
  adminBarStyle.value = rt['site.admin_bar_style'] || 'floating'
  takeSnapshot()
}

async function saveSettings() {
  await updateSettings({
    logo_url: logoUrl.value,
    logo_position: logoPosition.value,
    logo_size: logoSize.value,
    show_title: showTitle.value,
    footer_text: footerText.value,
    admin_bar_style: adminBarStyle.value,
  })
  // Logo, title visibility, and footer text render into the static site —
  // rebuild so the public pages pick them up, as every prior owner of these
  // fields did after saving.
  await triggerBuild()
  takeSnapshot()
}

useSettingsSave(isDirty, saveSettings, loadSettings)

const { loading } = usePageLoad(loadSettings, error)
</script>

<template>
  <LoadingPlaceholder v-if="loading" :text="t('settings.brandingSettings.loadingSettings')" />

  <template v-else>
    <div class="max-w-xl">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <SectionCard :title="t('settings.brandingSettings.identity.title')" :subtitle="t('settings.brandingSettings.identity.subtitle')">
        <div class="space-y-3.5">
          <div data-setting-id="logo" class="space-y-3.5">
            <FormField :label="t('settings.brandingSettings.identity.logoUrlLabel')" :hint="t('settings.brandingSettings.identity.logoUrlHint')">
              <input v-model="logoUrl" type="text" class="input-base">
            </FormField>

            <div class="flex gap-4">
              <div class="flex-1">
                <FormField :label="t('settings.brandingSettings.identity.logoPositionLabel')">
                  <SegmentedControl
                    v-model="logoPositionDisplay"
                    :options="LOGO_POSITION_OPTIONS"
                    :aria-label="t('settings.brandingSettings.identity.logoPositionLabel')"
                  />
                </FormField>
              </div>
              <div class="flex-1">
                <FormField :label="t('settings.brandingSettings.identity.logoSizeLabel')">
                  <SegmentedControl
                    v-model="logoSizeDisplay"
                    :options="LOGO_SIZE_OPTIONS"
                    :aria-label="t('settings.brandingSettings.identity.logoSizeLabel')"
                  />
                </FormField>
              </div>
            </div>
          </div>

          <div data-setting-id="show-site-title" class="flex items-center justify-between">
            <span class="text-sm text-admin-fg">{{ t('settings.brandingSettings.identity.showTitleLabel') }}</span>
            <ToggleSwitch v-model="showTitle" :aria-label="t('settings.brandingSettings.identity.showTitleLabel')" />
          </div>

          <FormField data-setting-id="footer-text" :label="t('settings.brandingSettings.identity.footerTextLabel')" :hint="t('settings.brandingSettings.identity.footerTextHint')">
            <input v-model="footerText" type="text" class="input-base">
          </FormField>

          <FormField data-setting-id="admin-bar-style" :label="t('settings.brandingSettings.identity.adminBarStyleLabel')" :hint="t('settings.brandingSettings.identity.adminBarStyleHint')">
            <SegmentedControl
              v-model="adminBarStyle"
              :options="ADMIN_BAR_STYLE_OPTIONS"
              :aria-label="t('settings.brandingSettings.identity.adminBarStyleLabel')"
            />
          </FormField>
        </div>
      </SectionCard>

      <SectionCard
        :title="t('settings.brandingSettings.siteTools.title')"
        :subtitle="t('settings.brandingSettings.siteTools.subtitle')"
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
