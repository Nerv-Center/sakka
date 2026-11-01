<script setup lang="ts">
import { ref, computed } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { getHomeSections, previewHomeSections, listSpaces, listAllPosts, getPortalConfig, updatePortalConfig, triggerBuild, getSettings, getHeroStyles, type PortalConfig } from '@/api/client'
import { homePreviewUrl } from '@/api/home-preview'
import type { SpaceInfo, PostEntry, SpaceSection, SpaceSectionTypeDef } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'
import { useSaveState } from '@/composables/useSaveState'
import { useAdminTheme } from '@/composables/useAdminTheme'
import SectionsEditor from '@/kanri/panels/SectionsEditor.vue'

const { t } = useI18n()
const route = useRoute()
// The preview renders in the admin's working light/dark mode.
const { resolvedMode } = useAdminTheme()
// Mounted two ways: inside a theme workspace (/admin/themes/:slug/portal) or
// as the top-level nav entry (/admin/portal) — the latter edits the default
// theme's portal.
const routeSlug = computed(() => route.params.slug as string | undefined)
const resolvedDefault = ref('vanilla-base')
const themeSlug = computed(() => routeSlug.value ?? resolvedDefault.value)

const { saving, saveStatus, error, save: doSave } = useSaveState()

// Branding owns navigation, logo and footer settings. Portal reads them only
// to surround its section preview with the site's saved chrome.
const displayNavLinks = ref<{ label: string; url: string; icon: string }[]>([])
const displayHeader = ref<PortalConfig['header']>({ logo_url: '', logo_position: 'left', logo_size: 'medium', show_title: 'true' })
const displayFooter = ref<PortalConfig['footer']>({ text: '' })

type FieldDef = { name: string; label: string; field_type: string; default?: unknown; options?: string[] }

const sections = ref<SpaceSection[]>([])
const original = ref('')
const sectionTypes = ref<SpaceSectionTypeDef[]>([])
const layoutFields = ref<FieldDef[]>([])

// Preview chrome toggles: control whether the preview shows header/footer.
const showHeader = ref(true)
const showFooter = ref(true)

// Data for the live preview feed inside SectionsEditor.
const spacesData = ref<SpaceInfo[]>([])
const postsData = ref<PostEntry[]>([])
// Hero style mode lookup: key → mode ('focus' | 'carousel').
const heroModes = ref<Record<string, string>>({})

const isDirty = computed(() => JSON.stringify(sections.value) !== original.value)

const { loading } = usePageLoad(async () => {
  if (!routeSlug.value) {
    const s = await getSettings()
    resolvedDefault.value = s.config.default_theme ?? 'vanilla-base'
  }
  // Portal data is instance-scoped; themeSlug is only the PREVIEW context.
  const [data, portal, spaces, posts, heroStylePairs] = await Promise.all([
    getHomeSections(),
    getPortalConfig(),
    listSpaces(),
    listAllPosts(),
    getHeroStyles(themeSlug.value).catch(() => [] as [string, string][]),
  ])
  sections.value = data.sections as SpaceSection[]
  sectionTypes.value = data.types
  layoutFields.value = data.layout_fields || []
  original.value = JSON.stringify(data.sections)
  spacesData.value = spaces
  postsData.value = posts.sort((a: PostEntry, b: PostEntry) => (b.date || '').localeCompare(a.date || ''))
  heroModes.value = Object.fromEntries(heroStylePairs)
  // Nav links from portal config. The wire contract only guarantees "an
  // array" (the engine validates `Array.isArray`, not each entry's shape),
  // so this narrows the same way `data.sections as SpaceSection[]` does above.
  const rawNavLinks = portal.nav_links as { label: string; url: string; icon?: string }[]
  displayNavLinks.value = rawNavLinks?.length ? rawNavLinks.map(l => ({ label: l.label, url: l.url, icon: l.icon ?? '' })) : []
  // Header/footer chrome: read-only display data for the live preview (see
  // the displayHeader/displayFooter declaration above for why).
  displayHeader.value = portal.header
  displayFooter.value = portal.footer
}, error)

// ── Preview chrome computeds ──────────────────────────────────────────
// Lifted from the old buildPreviewPage — now passed to SectionsEditor so it
// can include the home header/footer in its live preview document.

function esc(s: unknown): string {
  if (!s) return ''
  return String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')
}

const previewHeaderHtml = computed((): string => {
  if (!showHeader.value) return ''
  const navLinksHtml = displayNavLinks.value.map(l =>
    `<li><a class="sakka-site-header-link" href="${esc(l.url)}">${l.icon ? esc(l.icon) + ' ' : ''}${esc(l.label)}</a></li>`
  ).join('\n            ')
  const logoSizeMap: Record<string, string> = { small: '24px', medium: '32px', large: '48px' }
  const logoUrl = displayHeader.value.logo_url
  const logoHtml = logoUrl
    ? `<img src="/media/${esc(logoUrl)}" alt="Logo" style="width:${logoSizeMap[displayHeader.value.logo_size] || '32px'};height:auto;object-fit:contain;">`
    : ''
  const titleSpan = displayHeader.value.show_title !== 'false' ? `<span>Homepage Preview</span>` : ''
  const titleContent = logoUrl
    ? (displayHeader.value.logo_position === 'right' ? titleSpan + logoHtml : logoHtml + titleSpan)
    : titleSpan || 'Homepage Preview'
  return `<header class="site-header sakka-site-header">
    <nav class="site-nav sakka-site-header-nav">
        <a href="#" class="site-title sakka-site-header-title${logoUrl ? ' site-title--has-logo' : ''}" style="${logoUrl ? 'display:flex;align-items:center;gap:0.5rem;' : ''}">${titleContent}</a>
        <ul class="sakka-site-header-links">
            ${navLinksHtml}
        </ul>
        <button id="theme-toggle" class="theme-toggle sakka-site-header-theme-toggle" aria-label="Toggle dark mode">
            <svg id="theme-icon-sun" xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="5"/><line x1="12" y1="1" x2="12" y2="3"/><line x1="12" y1="21" x2="12" y2="23"/><line x1="4.22" y1="4.22" x2="5.64" y2="5.64"/><line x1="18.36" y1="18.36" x2="19.78" y2="19.78"/><line x1="1" y1="12" x2="3" y2="12"/><line x1="21" y1="12" x2="23" y2="12"/><line x1="4.22" y1="19.78" x2="5.64" y2="18.36"/><line x1="18.36" y1="5.64" x2="19.78" y2="4.22"/></svg>
            <svg id="theme-icon-moon" xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z"/></svg>
        </button>
    </nav>
    </header>`
})

const previewFooterHtml = computed((): string => {
  if (!showFooter.value) return ''
  const footerText = displayFooter.value.text
  const footerContent = footerText.trim()
    ? `<p class="footer-custom sakka-site-footer-text">${esc(footerText)}</p>`
    : `<p class="footer-title sakka-site-footer-text">Homepage Preview</p>
        <p class="footer-powered sakka-site-footer-powered">Powered by <a href="https://codeberg.org/sakka">Sakka</a></p>`
  return `<footer class="site-footer sakka-site-footer"><div class="footer-wrap">
        ${footerContent}
    </div></footer>`
})

// ── Server preview (kept in shell; the client preview lives in SectionsEditor) ─
const previewLoading = ref(false)

async function renderServerPreview() {
  previewLoading.value = true
  try {
    const { token } = await previewHomeSections(sections.value, themeSlug.value)
    window.open(homePreviewUrl(token), '_blank')
  } catch (e) {
    console.error('Server preview failed:', e)
  } finally {
    previewLoading.value = false
  }
}

function openPreviewTab() {
  window.open(import.meta.env.DEV ? 'http://localhost:4444/' : '/', '_blank')
}

// Omitted chrome keys stay unchanged, even if Branding saved newer values.
function save() {
  doSave(async () => {
    await updatePortalConfig({ sections: sections.value })
    original.value = JSON.stringify(sections.value)
    await triggerBuild()
  })
}
</script>

<template>
  <div class="home-portal">
    <!-- ── Shared header bar ─────────────────────────────────── -->
    <div class="portal-head">
      <div>
        <h1 class="portal-title">{{ t('pages.homeSectionsPage.title') }}</h1>
        <p class="portal-subtitle">{{ t('pages.homeSectionsPage.subtitle') }}</p>
      </div>
      <div class="head-actions">
        <span v-if="saveStatus === 'saved'" class="save-status">{{ t('pages.homeSectionsPage.saved') }}</span>
        <!-- Header/Footer preview toggles: control what SectionsEditor includes in
             its live preview chrome. -->
        <button
          class="preview-toggle"
          :class="{ active: showHeader }"
          :aria-pressed="showHeader"
          @click="showHeader = !showHeader"
          :title="t('pages.homeSectionsPage.toggleHeaderTitle')"
        >{{ t('pages.homeSectionsPage.tabHeader') }}</button>
        <button
          class="preview-toggle"
          :class="{ active: showFooter }"
          :aria-pressed="showFooter"
          @click="showFooter = !showFooter"
          :title="t('pages.homeSectionsPage.toggleFooterTitle')"
        >{{ t('pages.homeSectionsPage.tabFooter') }}</button>
        <button
          class="preview-action"
          :disabled="previewLoading"
          @click="renderServerPreview"
          :title="t('pages.homeSectionsPage.serverPreviewTitle')"
        >
          <div class="i-carbon-cloud text-sm"></div>
        </button>
        <button class="preview-action" @click="openPreviewTab" :title="t('pages.homeSectionsPage.openInNewTabTitle')">
          <div class="i-carbon-launch text-sm"></div>
        </button>
        <button
          class="btn-primary"
          :disabled="!isDirty || saving"
          @click="save"
        >
          {{ saving ? t('pages.homeSectionsPage.saving') : t('pages.homeSectionsPage.save') }}
        </button>
      </div>
    </div>

    <div v-if="error" class="portal-error">{{ error }}</div>

    <div v-if="loading" class="portal-loading">{{ t('pages.homeSectionsPage.loading') }}</div>

    <template v-else>
      <div class="content-fill">
        <SectionsEditor
          :scope="null"
          v-model="sections"
          :section-types="sectionTypes"
          :layout-fields="layoutFields"
          :posts="postsData"
          :spaces="spacesData"
          :hero-modes="heroModes"
          :theme="themeSlug"
          :mode="resolvedMode"
          :brand="'Homepage'"
          :preview-header="previewHeaderHtml"
          :preview-footer="previewFooterHtml"
          :home-chrome="{
            nav_links: displayNavLinks,
            header: displayHeader,
            footer: displayFooter,
          }"
        />
      </div>

    </template>
  </div>
</template>

<style scoped>
/* ── Home portal shell ─────────────────────────────────────────── */
.home-portal {
  container: home-portal / inline-size;
  min-width: 0;
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  overflow: hidden;
}

/* ── Shared portal header bar ──────────────────────────────────── */
.portal-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  padding: 22px 22px 14px 28px;
  flex-shrink: 0;
}
.portal-title {
  font-size: 22px;
  font-weight: 600;
  letter-spacing: -0.01em;
  margin: 0 0 4px;
  color: var(--admin-fg);
}
.portal-subtitle {
  font-size: 0.72rem;
  color: var(--admin-muted);
  margin: 0;
}
.head-actions {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}
.save-status {
  font-size: 0.72rem;
  color: var(--admin-muted);
}

.portal-error {
  margin: 0 28px 8px;
  padding: 0.5rem 0.75rem;
  background: var(--admin-surface);
  border: 1px solid var(--admin-danger);
  border-radius: 0.375rem;
  color: var(--admin-danger);
  font-size: 0.78rem;
}

.portal-loading {
  text-align: center;
  padding: 3rem;
  color: var(--admin-muted);
  font-size: 0.875rem;
}

/* SectionsEditor fills the remaining height. */
.content-fill {
  flex: 1;
  min-height: 0;
  overflow: hidden;
}

/* ── Header-bar action buttons ─────────────────────────────────── */
.preview-toggle {
  font-size: 0.62rem;
  font-weight: 500;
  padding: 0.15rem 0.4rem;
  border: 1px solid var(--admin-border);
  border-radius: 0.25rem;
  background: var(--admin-surface);
  color: var(--admin-muted);
  cursor: pointer;
  transition: all 0.15s;
}
.preview-toggle.active {
  background: var(--admin-accent-soft);
  border-color: var(--admin-accent);
  color: var(--admin-accent);
}
.preview-toggle:hover { border-color: var(--admin-accent); }
.preview-action {
  background: none;
  border: none;
  color: var(--admin-muted);
  cursor: pointer;
  padding: 0.25rem;
  border-radius: 0.25rem;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: all 0.15s;
}
.preview-action:hover { color: var(--admin-accent); background: var(--admin-accent-soft); }
.preview-action:disabled { opacity: 0.5; cursor: default; }

@container home-portal (max-width: 42rem) {
  .portal-head { flex-wrap: wrap; padding: .75rem; }
  .head-actions { flex-wrap: wrap; width: 100%; gap: .375rem; }
  .head-actions .btn-primary { margin-left: auto; }
  .head-actions button { min-height: 2.75rem; }
  .head-actions .preview-action { min-width: 2.75rem; }
}
</style>
