<script setup lang="ts">
import { ref, computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { getSettings, getLspStatus, updateSettings, triggerBuild } from '@/api/client'
import type { LspStatus } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'
import { useFormSnapshot } from '@/composables/useFormSnapshot'
import { useSettingsSave } from '@/composables/useSettingsSave'
import ErrorBanner from '@/components/ui/ErrorBanner.vue'
import LoadingPlaceholder from '@/components/ui/LoadingPlaceholder.vue'
import FormField from '@/components/ui/FormField.vue'
import SectionCard from '@/components/ui/SectionCard.vue'
import SearchSelect from '@/components/ui/SearchSelect.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import NumberStepper from '@/components/ui/NumberStepper.vue'
import LicensePicker from '@/components/ui/LicensePicker.vue'
import Badge from '@/components/ui/Badge.vue'

const { t } = useI18n()

const defaultTheme = ref('')
const homepageTheme = ref('')
const themes = ref<string[]>([])
const postsPerPage = ref(10)
const defaultLicense = ref('')
const defaultVisibility = ref('public')
const showLicenseFooter = ref(true)
const showLicenseBadge = ref(true)
const tinymistLsp = ref(true)
const lspStatus = ref<LspStatus | null>(null)

const error = ref('')
const { isDirty, takeSnapshot } = useFormSnapshot(() => [
  defaultTheme.value, homepageTheme.value,
  postsPerPage.value, defaultLicense.value, defaultVisibility.value,
  showLicenseFooter.value, showLicenseBadge.value,
  tinymistLsp.value,
])

async function loadSettings() {
  const [settings, status] = await Promise.all([getSettings(), getLspStatus()])
  defaultTheme.value = settings.config.default_theme ?? ''
  homepageTheme.value = settings.runtime_settings['site.homepage_theme'] ?? ''
  themes.value = settings.themes
  postsPerPage.value = settings.config.posts_per_page ?? 10
  defaultLicense.value = settings.config.default_license ?? ''
  defaultVisibility.value = settings.config.default_visibility ?? 'public'
  showLicenseFooter.value = settings.config.show_license_footer ?? true
  showLicenseBadge.value = settings.config.show_license_badge ?? true
  tinymistLsp.value = settings.config.editor?.tinymist_lsp ?? true
  lspStatus.value = status
  takeSnapshot()
}

useSettingsSave(isDirty, saveSettings, loadSettings)

const { loading } = usePageLoad(loadSettings, error)

const themeOptions = computed(() => [
  { name: t('settings.contentSettings.themes.defaultTheme'), slug: '' },
  ...themes.value
    .filter(x => x.toLowerCase() !== 'vanilla-base')
    .map(x => ({ name: x, slug: x })),
])

const homepageThemeOptions = computed(() => [
  { name: t('settings.contentSettings.themes.sameAsSiteTheme'), slug: '' },
  ...themes.value.map(x => ({ name: x, slug: x })),
])

// Site-wide default post visibility. Private is intentionally absent — a
// site-wide default of "private for everything" makes no sense; spaces and
// individual posts can still go private. A space may override this default.
const visibilityOptions = computed(() => [
  { name: t('settings.contentSettings.visibility.public'), slug: 'public' },
  { name: t('settings.contentSettings.visibility.unlisted'), slug: 'unlisted' },
])

async function saveSettings() {
  await updateSettings({
    default_theme: defaultTheme.value || undefined,
    homepage_theme: homepageTheme.value || undefined,
    posts_per_page: postsPerPage.value,
    default_license: defaultLicense.value || undefined,
    default_visibility: defaultVisibility.value || undefined,
    show_license_footer: showLicenseFooter.value,
    show_license_badge: showLicenseBadge.value,
    editor_tinymist_lsp: tinymistLsp.value,
  })
  await triggerBuild()
  takeSnapshot()
}
</script>

<template>
  <LoadingPlaceholder v-if="loading" :text="t('settings.contentSettings.loadingSettings')" />

  <template v-else>
    <div class="max-w-xl">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <SectionCard :title="t('settings.contentSettings.themes.title')">
        <div class="space-y-3.5">
          <FormField data-setting-id="site-theme" :label="t('settings.contentSettings.themes.siteThemeLabel')" :hint="t('settings.contentSettings.themes.siteThemeHint')">
            <SearchSelect v-model="defaultTheme" :options="themeOptions" :placeholder="t('settings.contentSettings.themes.defaultTheme')" />
          </FormField>
          <FormField data-setting-id="homepage-theme" :label="t('settings.contentSettings.themes.homepageThemeLabel')" :hint="t('settings.contentSettings.themes.homepageThemeHint')">
            <SearchSelect v-model="homepageTheme" :options="homepageThemeOptions" :placeholder="t('settings.contentSettings.themes.sameAsSiteTheme')" />
          </FormField>
        </div>
      </SectionCard>

      <SectionCard :title="t('settings.contentSettings.defaults.title')" class="mt-5">
        <p class="text-xs text-admin-muted -mt-3 mb-4">{{ t('settings.contentSettings.defaults.hint') }}</p>
        <div class="space-y-3.5">
          <div class="flex gap-4">
            <div class="w-36">
              <FormField data-setting-id="posts-per-page" :label="t('settings.contentSettings.defaults.postsPerPageLabel')" :hint="t('settings.contentSettings.defaults.postsPerPageHint')">
                <NumberStepper
                  :model-value="postsPerPage"
                  :min="1"
                  :max="100"
                  @update:model-value="postsPerPage = $event ?? 10"
                />
                <!-- 10 matches loadSettings' `settings.config.posts_per_page ?? 10` fallback -->
              </FormField>
            </div>
            <div class="flex-1">
              <FormField data-setting-id="default-license" :label="t('settings.contentSettings.defaults.defaultLicenseLabel')" :hint="t('settings.contentSettings.defaults.defaultLicenseHint')">
                <LicensePicker v-model="defaultLicense" size="small" />
              </FormField>
            </div>
          </div>

          <FormField data-setting-id="default-visibility" :label="t('settings.contentSettings.defaults.defaultVisibilityLabel')" :hint="t('settings.contentSettings.defaults.defaultVisibilityHint')">
            <SearchSelect v-model="defaultVisibility" :options="visibilityOptions" data-testid="default-visibility" />
          </FormField>

          <div class="border-t border-admin-border pt-3.5 space-y-3">
            <div class="flex items-center justify-between" data-setting-id="show-license-footer">
              <div>
                <span class="text-sm text-admin-fg">{{ t('settings.contentSettings.license.showFooterLabel') }}</span>
                <p class="text-xs text-admin-muted mt-0.5">{{ t('settings.contentSettings.license.showFooterHint') }}</p>
              </div>
              <ToggleSwitch v-model="showLicenseFooter" :aria-label="t('settings.contentSettings.license.showFooterLabel')" />
            </div>

            <div class="flex items-center justify-between" data-setting-id="show-license-badge" :class="{ 'op-40': !showLicenseFooter }">
              <div>
                <span class="text-sm text-admin-fg">{{ t('settings.contentSettings.license.showBadgeLabel') }}</span>
                <p class="text-xs text-admin-muted mt-0.5">{{ t('settings.contentSettings.license.showBadgeHint') }}</p>
              </div>
              <ToggleSwitch
                v-model="showLicenseBadge"
                :disabled="!showLicenseFooter"
                :aria-label="t('settings.contentSettings.license.showBadgeLabel')"
              />
            </div>
          </div>
        </div>
      </SectionCard>

      <SectionCard :title="t('settings.contentSettings.editor.title')" class="mt-5">
        <div class="flex items-center justify-between" data-setting-id="tinymist-lsp">
          <div>
            <span class="text-sm text-admin-fg">{{ t('settings.contentSettings.editor.tinymistLabel') }}</span>
            <Badge variant="warning" size="xs" class="ml-1.5">{{ t('settings.restartBadge') }}</Badge>
            <p class="text-xs text-admin-muted mt-0.5">
              {{ t('settings.contentSettings.editor.tinymistHint') }}
            </p>
          </div>
          <ToggleSwitch v-model="tinymistLsp" :aria-label="t('settings.contentSettings.editor.tinymistLabel')" />
        </div>

        <div
          v-if="lspStatus"
          class="mt-2 flex items-start gap-2 text-xs"
          data-testid="tinymist-status"
        >
          <span
            class="inline-block w-1.5 h-1.5 rounded-full mt-1.5 shrink-0"
            :class="lspStatus.path
              ? 'bg-emerald-500'
              : tinymistLsp ? 'bg-amber-500' : 'bg-admin-muted'"
          ></span>
          <div v-if="lspStatus.path" class="text-admin-muted">
            {{ t('settings.contentSettings.editor.detectedAt') }} <code class="font-mono text-admin-fg">{{ lspStatus.path }}</code>
            <span class="text-admin-muted">
              ({{ t('settings.contentSettings.editor.via') }} {{ lspStatus.source === 'env' ? 'SAKKA_TINYMIST_PATH' : 'PATH' }})
            </span>
          </div>
          <div v-else-if="tinymistLsp" class="text-amber-600">
            {{ t('settings.contentSettings.editor.notDetectedLspOn') }}
          </div>
          <div v-else class="text-admin-muted">
            {{ t('settings.contentSettings.editor.notDetectedLspOff') }}
          </div>
        </div>
      </SectionCard>
    </div>
  </template>
</template>
