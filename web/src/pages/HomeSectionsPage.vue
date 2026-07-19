<script setup lang="ts">
import { ref, computed } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { getHomeSections, previewHomeSections, listSpaces, listAllPosts, getPortalConfig, updatePortalConfig, triggerBuild, getSettings, getHeroStyles, type PortalConfig } from '@/api/client'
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

// ── Tabs ──────────────────────────────────────────────────────────────
// 'footer' retired with the footer-text field: it moved to Settings ->
// Branding and had no other content on this tab.
const activeTab = ref<'header' | 'content'>('content')

// ── Nav links (Header tab) ────────────────────────────────────────────
interface NavLinkEntry {
  label: string
  url: string
  icon: string
}
const navLinks = ref<NavLinkEntry[]>([])
const originalNavLinks = ref('')

function addNavLink() {
  navLinks.value.push({ label: '', url: '', icon: '' })
}
function removeNavLink(i: number) {
  navLinks.value.splice(i, 1)
}
function moveNavLink(i: number, dir: -1 | 1) {
  const j = i + dir
  if (j < 0 || j >= navLinks.value.length) return
  const tmp = navLinks.value[i]!
  navLinks.value[i] = navLinks.value[j]!
  navLinks.value[j] = tmp
}
const validNavLinks = computed(() =>
  navLinks.value.filter(l => l.label.trim() && l.url.trim())
)

// ── Header/footer chrome display (read-only) ──────────────────────────
// Settings -> Branding (pages/settings/BrandingSettings.vue) is the only
// editor for logo_url/logo_position/logo_size/show_title/footer_text now —
// editing the same value in two places is exactly what that page exists to
// prevent. This page still needs the *persisted* values, though: they feed
// SectionsEditor's live preview (previewHeaderHtml/previewFooterHtml below,
// and the homeChrome prop) so the section-editing view keeps rendering an
// accurate header/footer around the sections being worked on here. Sourced
// from the same getPortalConfig() call already made below; never written
// back — updatePortalConfig's payload no longer sends header/footer at all.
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

const isDirty = computed(() => JSON.stringify(sections.value) !== original.value
  || showHeader.value !== originalToggles.header
  || showFooter.value !== originalToggles.footer
  || JSON.stringify(validNavLinks.value) !== originalNavLinks.value)
const originalToggles = { header: true, footer: true }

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
  navLinks.value = rawNavLinks?.length ? rawNavLinks.map(l => ({ label: l.label, url: l.url, icon: l.icon ?? '' })) : []
  originalNavLinks.value = JSON.stringify(validNavLinks.value)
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
  const navLinksHtml = validNavLinks.value.map(l =>
    `<li><a href="${esc(l.url)}">${l.icon ? esc(l.icon) + ' ' : ''}${esc(l.label)}</a></li>`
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
  return `<header class="site-header">
    <nav class="site-nav">
        <a href="#" class="site-title${logoUrl ? ' site-title--has-logo' : ''}" style="${logoUrl ? 'display:flex;align-items:center;gap:0.5rem;' : ''}">${titleContent}</a>
        <ul>
            ${navLinksHtml}
        </ul>
        <button id="theme-toggle" class="theme-toggle" aria-label="Toggle dark mode">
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
    ? `<p class="footer-custom">${esc(footerText)}</p>`
    : `<p class="footer-title">Homepage Preview</p>
        <p class="footer-powered">Powered by <a href="https://codeberg.org/sakka">Sakka</a></p>`
  return `<footer class="site-footer"><div class="footer-wrap">
        ${footerContent}
    </div></footer>`
})

// ── Server preview (kept in shell; the client preview lives in SectionsEditor) ─
const previewLoading = ref(false)

async function renderServerPreview() {
  previewLoading.value = true
  try {
    await previewHomeSections(sections.value, themeSlug.value)
    window.open((import.meta.env.DEV ? '/_preview/' : '/') + '_home-preview.html?_t=' + Date.now(), '_blank')
  } catch (e) {
    console.error('Server preview failed:', e)
  } finally {
    previewLoading.value = false
  }
}

function openPreviewTab() {
  window.open(import.meta.env.DEV ? 'http://localhost:4444/' : '/', '_blank')
}

// ── Unified Save ──────────────────────────────────────────────────────
// Saves sections + nav links in one call. header/footer are Settings ->
// Branding's job now — see the save() body below for why they're absent.
function save() {
  doSave(async () => {
    // header/footer are intentionally absent: Settings -> Branding is their
    // only writer now. The backend leaves those keys unchanged when absent
    // from the PUT body (engine/src/api/home_sections.rs::update_portal_config
    // treats them as Option and skips unset ones).
    await updatePortalConfig({
      sections: sections.value,
      nav_links: validNavLinks.value.map(l => ({ label: l.label, url: l.url, icon: l.icon || undefined })),
    })
    original.value = JSON.stringify(sections.value)
    originalNavLinks.value = JSON.stringify(validNavLinks.value)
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
          v-if="activeTab === 'content'"
          class="preview-toggle"
          :class="{ active: showHeader }"
          @click="showHeader = !showHeader"
          :title="t('pages.homeSectionsPage.toggleHeaderTitle')"
        >{{ t('pages.homeSectionsPage.tabHeader') }}</button>
        <button
          v-if="activeTab === 'content'"
          class="preview-toggle"
          :class="{ active: showFooter }"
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
      <!-- Tabs -->
      <div class="editor-tabs">
        <button
          v-for="tab in [
            { id: 'header', label: t('pages.homeSectionsPage.tabHeader') },
            { id: 'content', label: t('pages.homeSectionsPage.tabContent') },
          ]"
          :key="tab.id"
          class="editor-tab"
          :class="{ 'editor-tab--active': activeTab === tab.id }"
          @click="activeTab = tab.id as typeof activeTab"
        >{{ tab.label }}</button>
      </div>

      <!-- ─── Content tab: SectionsEditor owns the full area ─── -->
      <div v-if="activeTab === 'content'" class="content-fill">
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
            nav_links: validNavLinks,
            header: displayHeader,
            footer: displayFooter,
          }"
        />
      </div>

      <!-- ─── Header tab ──────────────────────────────────────── -->
      <div v-else-if="activeTab === 'header'" class="tab-scroll">
        <!-- Logo & footer moved to Settings -> Branding (one editor per field) -->
        <div class="tab-section">
          <RouterLink to="/admin/settings/branding" class="branding-moved-link">
            <span class="i-carbon-launch"></span>
            {{ t('pages.homeSectionsPage.brandingMovedNotice') }}
          </RouterLink>
        </div>

        <!-- Navigation links -->
        <div class="tab-section">
          <h3 class="tab-section-title">{{ t('pages.homeSectionsPage.navigation') }}</h3>
          <p class="tab-hint">{{ t('pages.homeSectionsPage.navigationHint') }}</p>
          <div class="nav-link-list">
            <div
              v-for="(link, i) in navLinks"
              :key="i"
              class="nav-link-row"
            >
              <input
                v-model="link.icon"
                type="text"
                class="nav-link-icon"
                :placeholder="t('pages.homeSectionsPage.iconPlaceholder')"
                :title="t('pages.homeSectionsPage.iconTitle')"
              >
              <div class="nav-link-fields">
                <input v-model="link.label" type="text" :placeholder="t('pages.homeSectionsPage.labelPlaceholder')" class="nav-link-input">
                <input v-model="link.url" type="text" :placeholder="t('pages.homeSectionsPage.urlPlaceholder')" class="nav-link-input nav-link-url">
              </div>
              <div class="nav-link-controls">
                <button class="ctrl-btn" :disabled="i === 0" @click="moveNavLink(i, -1)" :title="t('pages.homeSectionsPage.moveUpTitle')">
                  <div class="i-carbon-chevron-up"></div>
                </button>
                <button class="ctrl-btn" :disabled="i === navLinks.length - 1" @click="moveNavLink(i, 1)" :title="t('pages.homeSectionsPage.moveDownTitle')">
                  <div class="i-carbon-chevron-down"></div>
                </button>
                <button class="ctrl-btn ctrl-btn--danger" @click="removeNavLink(i)" :title="t('pages.homeSectionsPage.removeTitle')">
                  <div class="i-carbon-close"></div>
                </button>
              </div>
            </div>
          </div>
          <button class="add-nav-link" @click="addNavLink">{{ t('pages.homeSectionsPage.addLink') }}</button>
        </div>
      </div>
    </template>
  </div>
</template>

<style scoped>
/* ── Home portal shell ─────────────────────────────────────────── */
.home-portal {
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

/* ── Tabs ──────────────────────────────────────────────────────── */
.editor-tabs {
  display: flex;
  gap: 0;
  margin: 0 28px 0;
  border: 1px solid var(--admin-border);
  border-radius: 0.5rem;
  overflow: hidden;
  background: var(--admin-surface);
  flex-shrink: 0;
}
.editor-tab {
  flex: 1;
  padding: 0.4rem 0;
  font-size: 0.72rem;
  font-weight: 500;
  color: var(--admin-muted);
  background: var(--admin-surface);
  border: none;
  cursor: pointer;
  transition: all 0.15s;
}
.editor-tab:not(:last-child) { border-right: 1px solid var(--admin-border); }
.editor-tab--active {
  color: var(--admin-accent);
  background: var(--admin-accent-soft);
  font-weight: 600;
}
.editor-tab:hover:not(.editor-tab--active) { background: var(--admin-bg); }

/* ── Content tab: SectionsEditor fills remaining height ────────── */
.content-fill {
  flex: 1;
  min-height: 0;
  overflow: hidden;
  /* small top margin below the tabs */
  margin-top: 10px;
}

/* ── Header/Footer tabs: scrollable form panel ─────────────────── */
.tab-scroll {
  flex: 1;
  overflow-y: auto;
  padding: 1rem 28px 2rem;
}

/* ── Tab content ──────────────────────────────────────────────── */
.tab-section { margin-bottom: 1rem; }
.tab-hint {
  font-size: 0.72rem;
  color: var(--admin-muted);
  margin: 0 0 0.75rem;
  line-height: 1.4;
}

/* ── Nav link editor ──────────────────────────────────────────── */
.nav-link-list {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}
.nav-link-row {
  display: flex;
  align-items: flex-start;
  gap: 0.4rem;
  padding: 0.5rem;
  background: var(--admin-surface);
  border: 1px solid var(--admin-border);
  border-radius: 0.375rem;
}
.nav-link-icon {
  width: 2.2rem;
  padding: 0.3rem;
  border: 1px solid var(--admin-border);
  border-radius: 0.25rem;
  font-size: 0.85rem;
  text-align: center;
  background: var(--admin-surface);
  color: var(--admin-fg);
  outline: none;
  flex-shrink: 0;
}
.nav-link-icon:focus { border-color: var(--admin-accent); }
.nav-link-fields {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
}
.nav-link-input {
  width: 100%;
  padding: 0.3rem 0.45rem;
  border: 1px solid var(--admin-border);
  border-radius: 0.25rem;
  font-size: 0.78rem;
  background: var(--admin-surface);
  color: var(--admin-fg);
  outline: none;
  box-sizing: border-box;
}
.nav-link-input:focus { border-color: var(--admin-accent); }
.nav-link-url { font-family: monospace; font-size: 0.7rem; }
.nav-link-controls {
  display: flex;
  flex-direction: column;
  gap: 0.15rem;
  padding-top: 0.1rem;
}
.add-nav-link {
  margin-top: 0.5rem;
  font-size: 0.72rem;
  color: var(--admin-accent);
  background: none;
  border: none;
  cursor: pointer;
  padding: 0;
}
.add-nav-link:hover { color: var(--admin-accent); text-decoration: underline; }

/* ── Tab section titles (Navigation) ───────────────────────────── */
.tab-section-title {
  font-size: 0.72rem;
  font-weight: 600;
  color: var(--admin-fg);
  margin: 0 0 0.5rem;
  text-transform: uppercase;
  letter-spacing: 0.04em;
}

/* ── Branding cross-link (logo/footer moved to Settings) ───────── */
.branding-moved-link {
  display: inline-flex;
  align-items: center;
  gap: 0.4rem;
  font-size: 0.75rem;
  color: var(--admin-accent);
  text-decoration: none;
}
.branding-moved-link:hover { text-decoration: underline; }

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

/* ── Nav controls ──────────────────────────────────────────────── */
.ctrl-btn {
  background: none;
  border: 1px solid transparent;
  border-radius: 0.25rem;
  padding: 0.15rem;
  cursor: pointer;
  color: var(--admin-muted);
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 0.9rem;
}
.ctrl-btn:hover:not(:disabled) { background: var(--admin-bg); color: var(--admin-fg); }
.ctrl-btn:disabled { opacity: 0.3; cursor: default; }
.ctrl-btn--danger:hover:not(:disabled) { background: var(--admin-bg); color: var(--admin-danger); }
</style>
