<script setup lang="ts">
import { ref, computed } from 'vue'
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
import LicensePicker from '@/components/ui/LicensePicker.vue'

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
  { name: 'Default', slug: '' },
  ...themes.value
    .filter(t => t.toLowerCase() !== 'vanilla-base')
    .map(t => ({ name: t, slug: t })),
])

const homepageThemeOptions = computed(() => [
  { name: 'Same as site theme', slug: '' },
  ...themes.value.map(t => ({ name: t, slug: t })),
])

// Site-wide default post visibility. Private is intentionally absent — a
// site-wide default of "private for everything" makes no sense; spaces and
// individual posts can still go private. A space may override this default.
const visibilityOptions = [
  { name: 'Public', slug: 'public' },
  { name: 'Unlisted', slug: 'unlisted' },
]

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
  <LoadingPlaceholder v-if="loading" text="Loading settings..." />

  <template v-else>
    <div class="max-w-xl">
      <ErrorBanner v-if="error" :message="error" @dismiss="error = ''" />

      <SectionCard title="Themes">
        <div class="space-y-3.5">
          <FormField label="Site Theme" hint="Default theme for content pages (posts, wikis, spaces).">
            <SearchSelect v-model="defaultTheme" :options="themeOptions" placeholder="Default" />
          </FormField>
          <FormField label="Homepage Theme" hint="Theme for the homepage. Falls back to site theme if unset.">
            <SearchSelect v-model="homepageTheme" :options="homepageThemeOptions" placeholder="Same as site theme" />
          </FormField>
        </div>
      </SectionCard>

      <SectionCard title="Content Defaults" class="mt-5">
        <p class="text-xs text-admin-muted -mt-3 mb-4">Default settings applied to new posts. Can be overridden per-post in the editor.</p>
        <div class="space-y-3.5">
          <div class="flex gap-4">
            <div class="w-36">
              <FormField label="Blog Posts Per Page" hint="Posts shown per page on the public blog index">
                <input
                  v-model.number="postsPerPage"
                  type="number"
                  min="1"
                  max="100"
                  class="input-base"
                >
              </FormField>
            </div>
            <div class="flex-1">
              <FormField label="Default License" hint="Copyright license shown on posts unless overridden">
                <LicensePicker v-model="defaultLicense" size="small" />
              </FormField>
            </div>
          </div>

          <FormField label="Default Visibility" hint="New posts start with this visibility unless changed per-post. A space may override it.">
            <SearchSelect v-model="defaultVisibility" :options="visibilityOptions" data-testid="default-visibility" />
          </FormField>

          <div class="border-t border-admin-border pt-3.5 space-y-3">
            <label class="flex items-center gap-3 cursor-pointer">
              <input
                v-model="showLicenseFooter"
                type="checkbox"
                class="w-4 h-4 rounded border-admin-border text-admin-accent focus:ring-admin-accent"
              >
              <div>
                <span class="text-sm text-admin-fg">Show license in post footer</span>
                <p class="text-xs text-admin-muted mt-0.5">Display the license name and link at the bottom of each post.</p>
              </div>
            </label>

            <label class="flex items-center gap-3 cursor-pointer" :class="{ 'op-40 pointer-events-none': !showLicenseFooter }">
              <input
                v-model="showLicenseBadge"
                type="checkbox"
                class="w-4 h-4 rounded border-admin-border text-admin-accent focus:ring-admin-accent"
                :disabled="!showLicenseFooter"
              >
              <div>
                <span class="text-sm text-admin-fg">Show license badge</span>
                <p class="text-xs text-admin-muted mt-0.5">Show the license icon (e.g. Creative Commons badge) alongside the text.</p>
              </div>
            </label>
          </div>
        </div>
      </SectionCard>

      <SectionCard title="Editor" class="mt-5">
        <label class="flex items-center gap-3 cursor-pointer">
          <input
            v-model="tinymistLsp"
            type="checkbox"
            class="w-4 h-4 rounded border-admin-border text-admin-accent focus:ring-admin-accent"
          >
          <div>
            <span class="text-sm text-admin-fg">Tinymist LSP</span>
            <p class="text-xs text-admin-muted mt-0.5">
              Real-time error diagnostics and smart autocomplete powered by the Tinymist language
              server. Requires the <code class="font-mono">tinymist</code> binary in PATH, or
              the <code class="font-mono">SAKKA_TINYMIST_PATH</code> env var set at server startup.
            </p>
          </div>
        </label>

        <div
          v-if="lspStatus"
          class="ml-7 mt-2 flex items-start gap-2 text-xs"
          data-testid="tinymist-status"
        >
          <span
            class="inline-block w-1.5 h-1.5 rounded-full mt-1.5 shrink-0"
            :class="lspStatus.path
              ? 'bg-emerald-500'
              : tinymistLsp ? 'bg-amber-500' : 'bg-admin-muted'"
          ></span>
          <div v-if="lspStatus.path" class="text-admin-muted">
            Detected at <code class="font-mono text-admin-fg">{{ lspStatus.path }}</code>
            <span class="text-admin-muted">
              (via {{ lspStatus.source === 'env' ? 'SAKKA_TINYMIST_PATH' : 'PATH' }})
            </span>
          </div>
          <div v-else-if="tinymistLsp" class="text-amber-600">
            Not detected — install tinymist on PATH, or set
            <code class="font-mono">SAKKA_TINYMIST_PATH</code> at server startup.
            The editor will return 503 for LSP requests until this resolves.
          </div>
          <div v-else class="text-admin-muted">
            Not detected (LSP is disabled, so this is fine).
          </div>
        </div>
      </SectionCard>
    </div>
  </template>
</template>
