<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { useRoute } from 'vue-router'
import { getHomeSections, previewHomeSections, listSpaces, listAllPosts, getPortalConfig, updatePortalConfig, triggerBuild, getSettings, getHeroStyles } from '@/api/client'
import type { SpaceInfo, PostEntry } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'
import { useSaveState } from '@/composables/useSaveState'
import { toErrorMessage } from '@/utils/error'
import { optionLabel } from '@/utils/optionLabels'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import PresetPicker from '@/components/ui/PresetPicker.vue'
import CardStyleGallery from '@/components/CardStyleGallery.vue'
import HeroStyleGallery from '@/components/HeroStyleGallery.vue'
import HeroDecoratorGallery from '@/components/HeroDecoratorGallery.vue'
import { blogLayoutPresets } from '@/components/ui/wireframes'

const route = useRoute()
// Mounted two ways: inside a theme workspace (/admin/themes/:slug/portal) or
// as the top-level nav entry (/admin/portal) — the latter edits the default
// theme's portal.
const routeSlug = computed(() => route.params.slug as string | undefined)
const resolvedDefault = ref('vanilla-base')
const themeSlug = computed(() => routeSlug.value ?? resolvedDefault.value)

const { saving, saveStatus, error, save: doSave } = useSaveState()

// ── Tabs ──────────────────────────────────────────────────────────────
const activeTab = ref<'header' | 'content' | 'footer'>('content')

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

// ── Logo / branding (Header tab) ─────────────────────────────────────
const logoUrl = ref('')
const logoPosition = ref('left')
const logoSize = ref('medium')
const showTitle = ref(true)
const originalBranding = ref('')

function brandingSnapshot() {
  return JSON.stringify({ logoUrl: logoUrl.value, logoPosition: logoPosition.value, logoSize: logoSize.value, showTitle: showTitle.value })
}

// ── Footer (Footer tab) ──────────────────────────────────────────────
const footerText = ref('')
const originalFooterText = ref('')

type Section = Record<string, unknown>
type FieldDef = { name: string; label: string; field_type: string; default?: unknown; options?: string[] }
type SectionTypeDef = { name: string; label: string; fields: FieldDef[] }

const sections = ref<Section[]>([])
const original = ref('')
const sectionTypes = ref<SectionTypeDef[]>([])
const layoutFields = ref<FieldDef[]>([])

// Page-level toggles
const showHeader = ref(true)
const showFooter = ref(true)

// Data for client-side preview rendering
const spacesData = ref<SpaceInfo[]>([])
const postsData = ref<PostEntry[]>([])
// Hero style mode lookup: key → mode ('focus' | 'carousel'). Loaded once at
// page load alongside the other data; used by renderHero to pick the layout.
const heroModes = ref<Record<string, string>>({})

const isDirty = computed(() => JSON.stringify(sections.value) !== original.value
  || showHeader.value !== originalToggles.header
  || showFooter.value !== originalToggles.footer
  || JSON.stringify(validNavLinks.value) !== originalNavLinks.value
  || footerText.value !== originalFooterText.value
  || brandingSnapshot() !== originalBranding.value)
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
  sections.value = data.sections
  sectionTypes.value = data.types
  layoutFields.value = data.layout_fields || []
  original.value = JSON.stringify(data.sections)
  spacesData.value = spaces
  postsData.value = posts.sort((a: PostEntry, b: PostEntry) => (b.date || '').localeCompare(a.date || ''))
  heroModes.value = Object.fromEntries(heroStylePairs)
  // Nav links from portal config
  navLinks.value = portal.nav_links?.length ? portal.nav_links.map(l => ({ label: l.label, url: l.url, icon: l.icon ?? '' })) : []
  originalNavLinks.value = JSON.stringify(validNavLinks.value)
  // Footer text
  footerText.value = portal.footer?.text || ''
  originalFooterText.value = footerText.value
  // Logo / branding
  logoUrl.value = portal.header?.logo_url || ''
  logoPosition.value = portal.header?.logo_position || 'left'
  logoSize.value = portal.header?.logo_size || 'medium'
  showTitle.value = portal.header?.show_title !== 'false'
  originalBranding.value = brandingSnapshot()
}, error)

function typeLabel(name: string) {
  return sectionTypes.value.find(t => t.name === name)?.label || name
}

function fieldsFor(type: string) {
  return sectionTypes.value.find(t => t.name === type)?.fields || []
}

function addSection(type: string) {
  const def = sectionTypes.value.find(t => t.name === type)
  const sec: Section = { type }
  const allFields = [...(def?.fields || []), ...layoutFields.value]
  for (const f of allFields) {
    if (f.default !== undefined) sec[f.name] = JSON.parse(JSON.stringify(f.default))
  }
  sections.value.push(sec)
}

function removeSection(index: number) {
  sections.value.splice(index, 1)
}

function moveUp(index: number) {
  if (index <= 0) return
  const arr = sections.value
  ;[arr[index - 1], arr[index]] = [arr[index]!, arr[index - 1]!]
}

function moveDown(index: number) {
  if (index >= sections.value.length - 1) return
  const arr = sections.value
  ;[arr[index], arr[index + 1]] = [arr[index + 1]!, arr[index]!]
}

function updateField(index: number, field: string, value: unknown) {
  sections.value[index] = { ...sections.value[index], [field]: value }
}

function updateSlugs(index: number, value: string) {
  const slugs = value.split('\n').map(s => s.trim()).filter(Boolean)
  sections.value[index] = { ...sections.value[index], slugs }
}

function slugsText(sec: Section): string {
  const slugs = sec.slugs
  return Array.isArray(slugs) ? slugs.join('\n') : ''
}

// ── Preview ────────────────────────────────────────────────────────
const previewRef = ref<HTMLIFrameElement | null>(null)
const previewLoading = ref(false)
// The live (client) preview re-implements rendering in JS; its spaces section
// and catalog hero only approximate the server render. The server preview (cloud)
// is the exact render — flag the gap when either is present.
const hasSpacesSection = computed(() =>
  sections.value.some(s => s.type === 'spaces' || s.type === 'hero')
)
// Asset URLs are relative on purpose: the preview document is served
// same-origin by /api/preview/html/{token}, and in dev Vite proxies
// /media + /static to the backend. An absolute backend origin here is
// cross-origin for the preview's CSP ('self') and gets blocked.

// Auto-update preview when sections or toggles change (debounced — each
// rebuild round-trips the preview endpoint).
let previewTimer: ReturnType<typeof setTimeout> | undefined
function schedulePreview() {
  clearTimeout(previewTimer)
  previewTimer = setTimeout(() => renderClientPreview(), 200)
}
watch(sections, schedulePreview, { deep: true })
watch([showHeader, showFooter], schedulePreview)
watch(navLinks, schedulePreview, { deep: true })
watch(footerText, schedulePreview)
watch([logoUrl, logoPosition, logoSize, showTitle], schedulePreview)

// The preview goes through POST /api/preview/html like FixturePreview does:
// the server injects the CSP nonce into script tags and serves the document
// same-origin. Writing the HTML into the iframe directly (doc.write/srcdoc)
// inherits the app's CSP, which blocks the theme-init inline script.
async function renderClientPreview() {
  if (!previewRef.value) return
  const html = buildPreviewPage()
  try {
    const res = await fetch('/api/preview/html', {
      method: 'POST',
      credentials: 'include',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ html }),
    })
    if (res.ok) {
      const { token } = await res.json()
      previewRef.value.src = `/api/preview/html/${token}`
      return
    }
  } catch { /* backend unavailable — fall through to blob */ }
  previewRef.value.src = URL.createObjectURL(new Blob([html], { type: 'text/html' }))
}

async function renderServerPreview() {
  previewLoading.value = true
  try {
    await previewHomeSections(sections.value, themeSlug.value)
    const url = (import.meta.env.DEV ? '/_preview/' : '/') + '_home-preview.html?_t=' + Date.now()
    if (previewRef.value) previewRef.value.src = url
  } catch (e) {
    console.error('Server preview failed:', e)
  } finally {
    previewLoading.value = false
  }
}

function save() {
  doSave(async () => {
    await updatePortalConfig({
      sections: sections.value,
      nav_links: validNavLinks.value.map(l => ({ label: l.label, url: l.url, icon: l.icon || undefined })),
      header: {
        logo_url: logoUrl.value,
        logo_position: logoPosition.value,
        logo_size: logoSize.value,
        show_title: showTitle.value ? 'true' : 'false',
      },
      footer: { text: footerText.value },
    })
    original.value = JSON.stringify(sections.value)
    originalNavLinks.value = JSON.stringify(validNavLinks.value)
    originalFooterText.value = footerText.value
    originalBranding.value = brandingSnapshot()
    await triggerBuild()
  })
}

function openPreviewTab() {
  window.open(import.meta.env.DEV ? 'http://localhost:4444/' : '/', '_blank')
}

// ── Client-side section renderers ──────────────────────────────────
function esc(s: unknown): string {
  if (!s) return ''
  return String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')
}

function buildPreviewPage(): string {
  const sectionsHtml = sections.value.map(renderSection).join('\n')

  const navLinksHtml = validNavLinks.value.map(l =>
    `<li><a href="${esc(l.url)}">${l.icon ? esc(l.icon) + ' ' : ''}${esc(l.label)}</a></li>`
  ).join('\n            ')

  const logoSizeMap: Record<string, string> = { small: '24px', medium: '32px', large: '48px' }
  const logoHtml = logoUrl.value
    ? `<img src="/media/${esc(logoUrl.value)}" alt="Logo" style="width:${logoSizeMap[logoSize.value] || '32px'};height:auto;object-fit:contain;">`
    : ''
  const titleSpan = showTitle.value ? `<span>Homepage Preview</span>` : ''
  const titleContent = logoUrl.value
    ? (logoPosition.value === 'right' ? titleSpan + logoHtml : logoHtml + titleSpan)
    : titleSpan || 'Homepage Preview'

  const headerHtml = showHeader.value ? `
    <header class="site-header">
    <nav class="site-nav">
        <a href="#" class="site-title${logoUrl.value ? ' site-title--has-logo' : ''}" style="${logoUrl.value ? 'display:flex;align-items:center;gap:0.5rem;' : ''}">${titleContent}</a>
        <ul>
            ${navLinksHtml}
        </ul>
        <button class="theme-toggle" aria-label="Toggle dark mode">
            <svg id="theme-icon-sun" xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="5"/><line x1="12" y1="1" x2="12" y2="3"/><line x1="12" y1="21" x2="12" y2="23"/><line x1="4.22" y1="4.22" x2="5.64" y2="5.64"/><line x1="18.36" y1="18.36" x2="19.78" y2="19.78"/><line x1="1" y1="12" x2="3" y2="12"/><line x1="21" y1="12" x2="23" y2="12"/><line x1="4.22" y1="19.78" x2="5.64" y2="18.36"/><line x1="18.36" y1="5.64" x2="19.78" y2="4.22"/></svg>
            <svg id="theme-icon-moon" xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z"/></svg>
        </button>
    </nav>
    </header>` : ''

  const footerContent = footerText.value.trim()
    ? `<p class="footer-custom">${esc(footerText.value)}</p>`
    : `<p class="footer-title">Homepage Preview</p>
        <p class="footer-powered">Powered by <a href="https://codeberg.org/sakka">Sakka</a></p>`

  const footerHtml = showFooter.value ? `
    <footer class="site-footer"><div class="footer-wrap">
        ${footerContent}
    </div></footer>` : ''

  return `<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <title>Homepage Preview</title>
    <link rel="preload" href="/static/themes/${themeSlug.value}/fonts/inter-variable.woff2" as="font" type="font/woff2" crossorigin>
    <link rel="stylesheet" href="/static/themes/${themeSlug.value}/style.css">
    <script>(()=>{var a=document.documentElement;var b=localStorage.getItem('theme');b&&a.setAttribute('data-theme',b)})()</` + `script>
</head>
<body>
${headerHtml}
    <main><div class="content-wrap"><div class="home">
${sectionsHtml}
    </div></div></main>
${footerHtml}
    <script src="/static/themes/${themeSlug.value}/theme.js" defer></` + `script>
</body>
</html>`
}

function renderSection(sec: Section): string {
  switch (sec.type) {
    case 'hero': return renderHero(sec)
    case 'recent_posts': return renderRecentPosts(sec)
    case 'spaces': return renderSpaces(sec)
    case 'featured_posts': return renderFeaturedPosts(sec)
    case 'text': return renderText(sec)
    default: return `<div style="padding:20px;color:#999;">Unknown section: ${sec.type}</div>`
  }
}

function renderHero(sec: Section): string {
  // Old splash fallback — back-compat for stored heroes with title/subtitle and no hero_style.
  if (!sec.hero_style && !sec.source && (sec.title || sec.subtitle)) {
    return `<section class="home-hero${sec.bg_image ? ' home-hero--bg' : ''}">
    ${sec.bg_image ? `<img src="/media/${esc(sec.bg_image)}" alt="" class="home-hero-bg-img">` : ''}
    <div class="home-hero-inner">
        ${sec.title ? '<h1>' + esc(sec.title) + '</h1>' : ''}
        ${sec.subtitle ? '<p class="home-hero-subtitle">' + esc(sec.subtitle) + '</p>' : ''}
        ${sec.cta_text && sec.cta_url ? '<a href="' + esc(sec.cta_url) + '" class="home-hero-cta">' + esc(sec.cta_text) + '</a>' : ''}
    </div>
</section>`
  }

  // Catalog hero — mirrors engine/scaffold/themes/vanilla-base/partials/hero.html.
  // Build items from already-loaded data based on source.
  const source = (sec.source as string) || 'spaces'
  const limit = Number(sec.limit) || 5
  interface HeroItem {
    title: string
    summary: string | null
    cover: string | null
    kicker: string
    link: string
    date: string
  }
  let items: HeroItem[]
  if (source === 'spaces') {
    items = spacesData.value.slice(0, limit).map(s => ({
      title: s.name,
      summary: s.description || null,
      cover: s.cover ? '/media/' + s.cover : null,
      kicker: s.space_type,
      link: '#',
      date: '',
    }))
  } else {
    // recent (or any other source) — fall back to postsData
    items = postsData.value.slice(0, limit).map(p => ({
      title: p.title,
      summary: p.summary || null,
      cover: p.cover ? '/media/' + p.cover : null,
      kicker: p.tags?.[0] || '',
      link: '#',
      date: p.date || '',
    }))
  }

  const heroStyle = (sec.hero_style as string) || 'focus'
  const mode = heroModes.value[heroStyle] || 'focus'
  const deco = (sec.decorator as string) || ''
  const img = (sec.hero_image as string) || ''
  const mascotSize = (sec.mascot_size as string) || 'lg'
  const mascotLayer = (sec.mascot_layer as string) || 'behind'
  const mascotAnchor = (sec.mascot_anchor as string) || 'bottom-right'
  const mascotFlip = !!sec.mascot_flip
  const topBar = !!sec.top_bar

  const decoClass = deco ? ` hero-deco--${esc(deco)}` : ''

  // Optional topbar
  const topBarHtml = topBar
    ? `<div class="hero-topbar"><div class="hero-brand">Homepage</div></div>`
    : ''

  let heroInner: string
  if (mode === 'carousel') {
    const slides = items.map(item => `<article class="carousel-slide hero-item">
      <div class="item-media">${item.cover ? `<img src="${esc(item.cover)}" alt="" loading="lazy">` : ''}</div>
      <div class="slide-panel"></div>
      <div class="slide-caption">
        ${item.kicker ? `<span class="item-kicker">${esc(item.kicker)}</span>` : ''}
        <h2 class="item-title">${esc(item.title)}</h2>
        ${item.summary ? `<p class="item-summary">${esc(item.summary)}</p>` : ''}
        <a class="item-cta" href="${esc(item.link)}">Read</a>
      </div>
    </article>`).join('')
    heroInner = `<div class="hero hero--${esc(heroStyle)} sakka-carousel" data-autoplay="true" data-interval="6000">
      <div class="carousel-viewport"><div class="carousel-track">${slides}</div></div>
      <button class="carousel-prev" aria-label="Previous"></button>
      <button class="carousel-next" aria-label="Next"></button>
      <div class="carousel-dots"></div>
    </div>`
  } else {
    // Focus layout: first item as lead, rest in sidebar
    const lead = items[0]
    const rest = items.slice(1)
    const leadHtml = lead ? `<article class="focus-lead hero-item" data-hero-lead="true">
      <a class="lead-link" href="${esc(lead.link)}">
        <div class="item-media">${lead.cover ? `<img src="${esc(lead.cover)}" alt="" loading="lazy">` : ''}${lead.kicker ? `<span class="lead-kicker"><span class="item-kicker">${esc(lead.kicker)}</span></span>` : ''}</div>
        <h2 class="item-title">${esc(lead.title)}</h2>
        ${lead.summary ? `<p class="item-summary">${esc(lead.summary)}</p>` : ''}
        <div class="item-meta">${esc(lead.date)}</div>
      </a>
    </article>` : ''
    const sidebarBg = (sec.sidebar_bg as string) || ''
    const sideItems = rest.map(item => `<li class="np-item">
      <a class="np-row" href="${esc(item.link)}"><span class="np-title">${esc(item.title)}</span><span class="np-meta">${esc(item.date)}</span></a>
      <div class="np-reveal"><div class="np-marquee">
        <span class="np-tick">${item.cover ? `<span class="thumb" style="background-image:url('${esc(item.cover)}')"></span>` : ''}<span class="tk">${esc(item.title)}<b>//</b></span></span>
        <span class="np-tick" aria-hidden="true">${item.cover ? `<span class="thumb" style="background-image:url('${esc(item.cover)}')"></span>` : ''}<span class="tk">${esc(item.title)}<b>//</b></span></span>
      </div></div>
    </li>`).join('')
    const sideHtml = rest.length
      ? `<aside class="focus-side${sidebarBg === 'solid' ? ' solid' : ''}"><div class="side-head">Homepage</div><ul class="np-index">${sideItems}</ul></aside>`
      : ''
    heroInner = `<div class="hero hero--${esc(heroStyle)}">${leadHtml}${sideHtml}</div>`
  }

  // Scroll cue when a decorator is set
  const scrollCue = deco ? `<a class="hero-scroll-cue" href="#content">Scroll</a>` : ''

  // Mascot when decorator + image are both set
  const mascotHtml = (deco && img)
    ? `<div class="hero-deco-image m-${esc(mascotSize)} m-${esc(mascotLayer)} m-anchor-${esc(mascotAnchor)}${mascotFlip ? ' m-flip' : ''}" aria-hidden="true">
      <img class="mascot-photo" src="/media/${esc(img)}" alt="">
    </div>`
    : ''

  return `<div class="hero-stage"><div class="hero-deco${decoClass}">${topBarHtml}${heroInner}${scrollCue}</div>${mascotHtml}</div>`
}

// ── Layout-aware collection renderers ──────────────────────────────
function postCard(p: PostEntry): string {
  return `<a href="#" class="post-card">
    ${p.cover ? `<img class="post-card-cover" src="/media/${esc(p.cover)}" alt="" loading="lazy">` : ''}
    <div class="post-card-body">
        <h3>${esc(p.title)}</h3>
        ${p.summary ? '<p>' + esc(p.summary) + '</p>' : ''}
        <div class="post-card-meta"><time>${esc(p.date)}</time></div>
    </div></a>`
}

function renderPostsLayout(posts: PostEntry[], layout: string): string {
  if (posts.length === 0) return '<p style="color:#888;padding:1rem 0;">No posts yet.</p>'
  const first = posts[0]!
  switch (layout) {
    case 'list':
      return `<div class="post-list">${posts.map(p => `
        <a href="#" class="post-list-item">
            <span class="post-list-date">${esc(p.date)}</span>
            <div class="post-list-content"><h3>${esc(p.title)}</h3>
                ${p.summary ? '<p>' + esc(p.summary) + '</p>' : ''}</div>
            ${p.tags?.length ? '<span class="post-list-badge">' + esc(p.tags[0]) + '</span>' : ''}
        </a>`).join('\n')}</div>`
    case 'masonry':
      return `<div class="masonry">${posts.map(p => p.cover
        ? `<a href="#" class="masonry-card">
            <img src="/media/${esc(p.cover)}" alt="" loading="lazy">
            <div class="masonry-overlay"><h3>${esc(p.title)}</h3></div>
        </a>`
        : `<a href="#" class="masonry-card" style="background:var(--accent);display:flex;align-items:center;justify-content:center;padding:1.5rem;min-height:8rem;">
            <h3 style="color:#fff;margin:0;text-align:center;font-size:1rem;">${esc(p.title)}</h3>
        </a>`).join('\n')}</div>`
    case 'magazine': {
      const sidebar = posts.slice(1, 4)
      const rest = posts.slice(4)
      return `<div class="mag-hero">${postCard(first)}
        ${sidebar.length ? `<div class="mag-sidebar-stack">${sidebar.map(p => `<a href="#" class="mag-sidebar-card">
            ${p.cover ? `<img src="/media/${esc(p.cover)}" alt="" loading="lazy">` : ''}
            <div class="post-card-body"><h3>${esc(p.title)}</h3></div></a>`).join('\n')}</div>` : ''}
      </div>${rest.length ? `<div class="post-cards">${rest.map(postCard).join('\n')}</div>` : ''}`
    }
    case 'broadsheet': {
      const side = posts.slice(1, 5)
      const more = posts.slice(5)
      return `<div class="broadsheet-lead">
        <a href="#" class="broadsheet-lead-article">
            ${first.cover ? `<img src="/media/${esc(first.cover)}" alt="" loading="lazy">` : ''}
            <h2>${esc(first.title)}</h2>
            ${first.summary ? '<p>' + esc(first.summary) + '</p>' : ''}</a>
        ${side.length ? `<div><p class="broadsheet-section-label">Latest</p>
            <ul class="broadsheet-sidebar-list">${side.map(p => `<li><a href="#"><h4>${esc(p.title)}</h4>
                <span class="bs-meta">${esc(p.date)}</span></a></li>`).join('\n')}</ul></div>` : ''}
      </div>${more.length ? `<p class="broadsheet-section-label">More Stories</p>
        <div class="broadsheet-columns">${more.map(p => `<a href="#" class="broadsheet-col-article">
            ${p.cover ? `<img src="/media/${esc(p.cover)}" alt="" loading="lazy">` : ''}
            <h4>${esc(p.title)}</h4></a>`).join('\n')}</div>` : ''}`
    }
    default:
      return `<div class="post-cards">${posts.map(postCard).join('\n')}</div>`
  }
}

function renderRecentPosts(sec: Section): string {
  const count = Number(sec.count) || 6
  const layout = (sec.layout as string) || 'cards'
  const spaceFilter = sec.space as string | undefined
  let posts = postsData.value
  if (spaceFilter) posts = posts.filter(p => p.space === spaceFilter)
  posts = posts.slice(0, count)
  return `<section class="home-recent-posts">
    <h2>Recent Posts</h2>
    ${renderPostsLayout(posts, layout)}
</section>`
}

function renderFeaturedPosts(sec: Section): string {
  const layout = (sec.layout as string) || 'cards'
  const slugs = Array.isArray(sec.slugs) ? sec.slugs as string[] : []
  const posts = slugs.map(slug => postsData.value.find(p => `${p.space}/${p.category}/${p.slug}` === slug)).filter(Boolean) as PostEntry[]
  return `<section class="home-featured-posts">
    ${sec.title ? '<h2>' + esc(sec.title) + '</h2>' : ''}
    ${renderPostsLayout(posts, layout)}
</section>`
}

function renderSpaces(sec: Section): string {
  const count = Number(sec.count) || 6
  const spaces = spacesData.value.slice(0, count)
  if (spaces.length === 0) return '<section class="home-spaces"><p style="color:#888;padding:1rem 0;">No spaces yet.</p></section>'
  const layout = (sec.layout as string) || 'cards'

  // Map spaces to post-like objects for layout reuse
  const asPosts = spaces.map(s => ({
    title: s.name,
    summary: s.description || null,
    date: '',
    slug: s.slug,
    space: s.slug,
    category: '',
    tags: [s.space_type],
    draft: false,
    publish_at: null,
    visibility: 'public',
    sticky: false,
    cover: s.cover || null,
  })) as PostEntry[]

  return `<section class="home-spaces">
    ${renderPostsLayout(asPosts, layout)}
</section>`
}

function renderText(sec: Section): string {
  return `<section class="home-text">
    ${sec.title ? '<h2>' + esc(sec.title) + '</h2>' : ''}
    ${sec.body ? '<div>' + sec.body + '</div>' : ''}
</section>`
}
</script>

<template>
  <div class="split-layout">
    <!-- Editor panel -->
    <div class="editor-panel">
      <div class="sections-header">
        <div>
          <h1>Portal</h1>
          <p class="sections-subtitle">Editing the portal page for the default theme.</p>
        </div>
        <div class="sections-actions">
          <span v-if="saveStatus === 'saved'" class="text-xs text-emerald-600">Saved</span>
          <button
            class="btn-primary"
            :disabled="!isDirty || saving"
            @click="save"
          >
            {{ saving ? 'Saving...' : 'Save' }}
          </button>
        </div>
      </div>

      <div v-if="error" class="sections-error">{{ error }}</div>

      <div v-if="loading" class="sections-loading">Loading...</div>

      <template v-else>
        <!-- Tabs -->
        <div class="editor-tabs">
          <button
            v-for="tab in [
              { id: 'header', label: 'Header' },
              { id: 'content', label: 'Content' },
              { id: 'footer', label: 'Footer' },
            ]"
            :key="tab.id"
            class="editor-tab"
            :class="{ 'editor-tab--active': activeTab === tab.id }"
            @click="activeTab = tab.id as typeof activeTab"
          >{{ tab.label }}</button>
        </div>

        <!-- ─── Header tab ──────────────────────────────────── -->
        <template v-if="activeTab === 'header'">
          <!-- Branding -->
          <div class="tab-section">
            <h3 class="tab-section-title">Branding</h3>
            <div class="branding-field">
              <label class="field-label">Logo image</label>
              <div class="logo-input-row">
                <input
                  v-model="logoUrl"
                  type="text"
                  class="nav-link-input"
                  placeholder="filename.png (from media library)"
                >
                <img
                  v-if="logoUrl"
                  :src="'/media/' + logoUrl"
                  class="logo-thumb"
                  alt="Logo preview"
                >
              </div>
            </div>
            <div class="branding-row">
              <div class="branding-field">
                <label class="field-label">Position</label>
                <div class="segmented">
                  <button
                    v-for="opt in ['left', 'right']"
                    :key="opt"
                    class="segmented-btn"
                    :class="{ 'segmented-btn--active': logoPosition === opt }"
                    @click="logoPosition = opt"
                  >{{ opt }}</button>
                </div>
              </div>
              <div class="branding-field">
                <label class="field-label">Size</label>
                <div class="segmented">
                  <button
                    v-for="opt in ['small', 'medium', 'large']"
                    :key="opt"
                    class="segmented-btn"
                    :class="{ 'segmented-btn--active': logoSize === opt }"
                    @click="logoSize = opt"
                  >{{ opt }}</button>
                </div>
              </div>
            </div>
            <div class="branding-field">
              <div class="toggle-row">
                <ToggleSwitch v-model="showTitle" />
                <span>Show site title text</span>
              </div>
            </div>
          </div>

          <!-- Navigation links -->
          <div class="tab-section">
            <h3 class="tab-section-title">Navigation</h3>
            <p class="tab-hint">Custom links added to the site navigation bar, alongside auto-generated space links.</p>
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
                  placeholder="🔗"
                  title="Emoji icon (optional)"
                >
                <div class="nav-link-fields">
                  <input v-model="link.label" type="text" placeholder="Label" class="nav-link-input">
                  <input v-model="link.url" type="text" placeholder="https://..." class="nav-link-input nav-link-url">
                </div>
                <div class="nav-link-controls">
                  <button class="ctrl-btn" :disabled="i === 0" @click="moveNavLink(i, -1)" title="Move up">
                    <div class="i-carbon-chevron-up"></div>
                  </button>
                  <button class="ctrl-btn" :disabled="i === navLinks.length - 1" @click="moveNavLink(i, 1)" title="Move down">
                    <div class="i-carbon-chevron-down"></div>
                  </button>
                  <button class="ctrl-btn ctrl-btn--danger" @click="removeNavLink(i)" title="Remove">
                    <div class="i-carbon-close"></div>
                  </button>
                </div>
              </div>
            </div>
            <button class="add-nav-link" @click="addNavLink">+ Add link</button>
          </div>
        </template>

        <!-- ─── Content tab ─────────────────────────────────── -->
        <template v-if="activeTab === 'content'">
        <!-- Section list -->
        <div class="section-list">
          <div
            v-for="(sec, i) in sections"
            :key="i"
            class="section-card"
          >
            <div class="section-card-header">
              <span class="section-type-badge">{{ typeLabel(sec.type as string) }}</span>
              <div class="section-card-controls">
                <button class="ctrl-btn" :disabled="i === 0" @click="moveUp(i)" title="Move up">
                  <div class="i-carbon-chevron-up"></div>
                </button>
                <button class="ctrl-btn" :disabled="i === sections.length - 1" @click="moveDown(i)" title="Move down">
                  <div class="i-carbon-chevron-down"></div>
                </button>
                <button class="ctrl-btn ctrl-btn--danger" @click="removeSection(i)" title="Remove">
                  <div class="i-carbon-trash-can"></div>
                </button>
              </div>
            </div>

            <!-- Section-specific fields (Content) -->
            <div v-if="fieldsFor(sec.type as string).length > 0" class="section-fields">
              <div class="field-group-label">Content</div>
              <div
                v-for="field in fieldsFor(sec.type as string)"
                :key="field.name"
                class="section-field"
              >
                <label v-if="field.field_type !== 'boolean'">{{ field.label }}</label>
                <template v-if="field.field_type === 'textarea'">
                  <textarea
                    :value="(sec[field.name] as string) || ''"
                    @input="updateField(i, field.name, ($event.target as HTMLTextAreaElement).value)"
                    rows="3"
                  ></textarea>
                </template>
                <template v-else-if="field.field_type === 'number'">
                  <input
                    type="number"
                    :value="sec[field.name] ?? field.default ?? ''"
                    @input="updateField(i, field.name, Number(($event.target as HTMLInputElement).value))"
                  />
                </template>
                <template v-else-if="field.field_type === 'boolean'">
                  <div class="section-toggle">
                    <ToggleSwitch
                      :model-value="!!sec[field.name]"
                      @update:model-value="updateField(i, field.name, $event)"
                    />
                    <span>{{ field.label }}</span>
                  </div>
                </template>
                <template v-else-if="field.field_type === 'slugs'">
                  <textarea
                    :value="slugsText(sec)"
                    @input="updateSlugs(i, ($event.target as HTMLTextAreaElement).value)"
                    rows="3"
                    placeholder="space/category/post (one per line)"
                  ></textarea>
                </template>
                <template v-else-if="field.field_type === 'image'">
                  <input
                    type="text"
                    :value="(sec[field.name] as string) || ''"
                    @input="updateField(i, field.name, ($event.target as HTMLInputElement).value)"
                    placeholder="filename.jpg (from media library)"
                  />
                </template>
                <template v-else-if="field.field_type === 'preset'">
                  <PresetPicker
                    :model-value="(sec[field.name] as string) || 'cards'"
                    :presets="blogLayoutPresets"
                    @update:model-value="updateField(i, field.name, $event)"
                  />
                </template>
                <template v-else-if="field.field_type === 'card_style'">
                  <CardStyleGallery
                    :model-value="(sec[field.name] as string) || ''"
                    :theme="themeSlug"
                    @update:model-value="updateField(i, field.name, $event)"
                  />
                </template>
                <template v-else-if="field.field_type === 'select'">
                  <select
                    :value="(sec[field.name] as string) ?? field.default ?? ''"
                    @change="updateField(i, field.name, ($event.target as HTMLSelectElement).value)"
                  >
                    <option v-for="opt in field.options || []" :key="opt" :value="opt">{{ optionLabel(opt) }}</option>
                  </select>
                </template>
                <template v-else-if="field.field_type === 'hero_style'">
                  <HeroStyleGallery
                    :model-value="(sec[field.name] as string) || 'focus'"
                    :theme="themeSlug"
                    @update:model-value="updateField(i, field.name, $event)"
                  />
                </template>
                <template v-else-if="field.field_type === 'hero_decorator'">
                  <HeroDecoratorGallery
                    :model-value="(sec[field.name] as string) || ''"
                    :theme="themeSlug"
                    @update:model-value="updateField(i, field.name, $event)"
                  />
                </template>
                <template v-else>
                  <input
                    type="text"
                    :value="(sec[field.name] as string) || ''"
                    @input="updateField(i, field.name, ($event.target as HTMLInputElement).value)"
                  />
                </template>
              </div>
            </div>

            <!-- Layout fields (Appearance) — bg_color hidden, will move to Style -->
            <div v-if="layoutFields.length > 0" class="section-fields">
              <div class="field-group-label">Layout</div>
              <div
                v-for="field in layoutFields"
                :key="field.name"
                class="section-field"
                v-show="field.name !== 'sticky_height' || !!sec['sticky']"
              >
                <template v-if="field.name === 'bg_color'"><!-- hidden: moving to Style editor --></template>
                <template v-else-if="field.field_type === 'boolean'">
                  <div class="section-toggle">
                    <ToggleSwitch
                      :model-value="!!sec[field.name]"
                      @update:model-value="updateField(i, field.name, $event)"
                    />
                    <span>{{ field.label }}</span>
                  </div>
                </template>
                <template v-else>
                  <label>{{ field.label }}</label>
                  <input
                    type="text"
                    :value="(sec[field.name] as string) || ''"
                    @input="updateField(i, field.name, ($event.target as HTMLInputElement).value)"
                  />
                </template>
              </div>
            </div>
          </div>
        </div>

        <!-- Add section -->
        <div class="add-section">
          <span class="add-section-label">Add section:</span>
          <div class="add-section-types">
            <button
              v-for="t in sectionTypes"
              :key="t.name"
              class="add-section-btn"
              @click="addSection(t.name)"
            >
              + {{ t.label }}
            </button>
          </div>
        </div>
        </template>

        <!-- ─── Footer tab ──────────────────────────────────── -->
        <template v-if="activeTab === 'footer'">
          <div class="tab-section">
            <p class="tab-hint">Custom footer text replaces the default "Powered by Sakka" footer.</p>
            <div class="footer-editor">
              <label class="footer-label">Footer text</label>
              <textarea
                v-model="footerText"
                rows="3"
                placeholder="© 2026 My Site. All rights reserved."
                class="footer-textarea"
              ></textarea>
              <p class="footer-note">Leave empty to show the default footer with your site title.</p>
            </div>
          </div>
        </template>
      </template>
    </div>

    <!-- Live preview panel -->
    <div class="preview-panel">
      <div class="preview-toolbar">
        <span class="preview-label">Preview</span>
        <div class="preview-actions">
          <button
            class="preview-toggle"
            :class="{ active: showHeader }"
            @click="showHeader = !showHeader"
            title="Toggle header"
          >Header</button>
          <button
            class="preview-toggle"
            :class="{ active: showFooter }"
            @click="showFooter = !showFooter"
            title="Toggle footer"
          >Footer</button>
          <span class="preview-divider"></span>
          <button
            class="preview-action"
            :disabled="previewLoading"
            @click="renderServerPreview"
            title="Full server-side render — shows exactly what visitors see"
          >
            <div class="i-carbon-cloud text-sm"></div>
          </button>
          <button class="preview-action" @click="renderClientPreview" title="Refresh preview">
            <div class="i-carbon-renew text-sm"></div>
          </button>
          <button class="preview-action" @click="openPreviewTab" title="Open in new tab">
            <div class="i-carbon-launch text-sm"></div>
          </button>
        </div>
      </div>
      <div v-if="hasSpacesSection" class="preview-approx">
        <span class="i-carbon-information"></span>
        Space cards are approximate here — use the <span class="i-carbon-cloud"></span> exact render to see the real card style.
      </div>
      <div v-if="previewLoading" class="preview-loading">Rendering server preview...</div>
      <!-- Same-origin admin preview served by /api/preview/html (nonce-injected),
           like FixturePreview — no sandbox: allow-scripts + allow-same-origin
           together defeat sandboxing anyway (the Chrome console warning). -->
      <iframe
        ref="previewRef"
        class="preview-iframe"
      ></iframe>
    </div>
  </div>
</template>

<style scoped>
/* ── Split layout ──────────────────────────────────────────────── */
.split-layout {
  display: flex;
  height: 100%;
  overflow: hidden;
}

.editor-panel {
  width: 380px;
  flex-shrink: 0;
  overflow-y: auto;
  padding: 1.25rem;
  border-right: 1px solid #e5e7eb;
  background: #f9fafb;
}

.preview-panel {
  flex: 1;
  display: flex;
  flex-direction: column;
  min-width: 0;
  background: #fff;
  position: relative;
}

/* ── Preview toolbar ───────────────────────────────────────────── */
.preview-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0.4rem 0.75rem;
  background: #f9fafb;
  border-bottom: 1px solid #e5e7eb;
  flex-shrink: 0;
}
.preview-label {
  font-size: 0.72rem;
  font-weight: 500;
  color: #6b7280;
}
.preview-actions {
  display: flex;
  gap: 0.25rem;
}
.preview-action {
  background: none;
  border: none;
  color: #9ca3af;
  cursor: pointer;
  padding: 0.25rem;
  border-radius: 0.25rem;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: all 0.15s;
}
.preview-action:hover { color: #6366f1; background: #eef2ff; }

.preview-approx {
  display: flex;
  align-items: center;
  gap: 0.35rem;
  padding: 0.3rem 0.75rem;
  font-size: 0.68rem;
  color: #92704a;
  background: #fdf6ec;
  border-bottom: 1px solid #f0e2cd;
  flex-shrink: 0;
}


.preview-loading {
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 2rem;
  color: #9ca3af;
  font-size: 0.8rem;
  position: absolute;
  inset: 0;
  top: 30px;
  background: rgba(255,255,255,0.8);
  z-index: 1;
}

.preview-iframe {
  flex: 1;
  width: 100%;
  border: none;
}

/* ── Editor header ─────────────────────────────────────────────── */
.sections-header {
  display: flex;
  justify-content: space-between;
  align-items: flex-start;
  margin-bottom: 1rem;
}

.sections-header h1 {
  font-size: 1.1rem;
  font-weight: 600;
  color: #1a1a1a;
  margin: 0;
}

.sections-subtitle {
  font-size: 0.72rem;
  color: #6b7280;
  margin: 0.2rem 0 0;
}

.sections-actions {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}

.sections-error {
  padding: 0.5rem 0.75rem;
  background: #fef2f2;
  border: 1px solid #fecaca;
  border-radius: 0.375rem;
  color: #b91c1c;
  font-size: 0.78rem;
  margin-bottom: 0.75rem;
}

.sections-loading {
  text-align: center;
  padding: 3rem;
  color: #9ca3af;
  font-size: 0.875rem;
}

/* ── Editor tabs ──────────────────────────────────────────────── */
.editor-tabs {
  display: flex;
  gap: 0;
  margin-bottom: 0.75rem;
  border: 1px solid #e5e7eb;
  border-radius: 0.5rem;
  overflow: hidden;
  background: #fff;
}
.editor-tab {
  flex: 1;
  padding: 0.4rem 0;
  font-size: 0.72rem;
  font-weight: 500;
  color: #6b7280;
  background: #fff;
  border: none;
  cursor: pointer;
  transition: all 0.15s;
}
.editor-tab:not(:last-child) { border-right: 1px solid #e5e7eb; }
.editor-tab--active {
  color: #4338ca;
  background: #eef2ff;
  font-weight: 600;
}
.editor-tab:hover:not(.editor-tab--active) { background: #f9fafb; }

/* ── Tab content ──────────────────────────────────────────────── */
.tab-section { margin-bottom: 1rem; }
.tab-hint {
  font-size: 0.72rem;
  color: #6b7280;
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
  background: #fff;
  border: 1px solid #e5e7eb;
  border-radius: 0.375rem;
}
.nav-link-icon {
  width: 2.2rem;
  padding: 0.3rem;
  border: 1px solid #d1d5db;
  border-radius: 0.25rem;
  font-size: 0.85rem;
  text-align: center;
  background: #fff;
  outline: none;
  flex-shrink: 0;
}
.nav-link-icon:focus { border-color: #6366f1; }
.nav-link-fields {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
}
.nav-link-input {
  width: 100%;
  padding: 0.3rem 0.45rem;
  border: 1px solid #d1d5db;
  border-radius: 0.25rem;
  font-size: 0.78rem;
  background: #fff;
  outline: none;
  box-sizing: border-box;
}
.nav-link-input:focus { border-color: #6366f1; }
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
  color: #6366f1;
  background: none;
  border: none;
  cursor: pointer;
  padding: 0;
}
.add-nav-link:hover { color: #4338ca; }

/* ── Branding / logo ─────────────────────────────────────────── */
.tab-section-title {
  font-size: 0.72rem;
  font-weight: 600;
  color: #374151;
  margin: 0 0 0.5rem;
  text-transform: uppercase;
  letter-spacing: 0.04em;
}
.branding-field {
  margin-bottom: 0.5rem;
}
.branding-row {
  display: flex;
  gap: 0.75rem;
}
.branding-row .branding-field {
  flex: 1;
}
.field-label {
  display: block;
  font-size: 0.62rem;
  font-weight: 500;
  color: #6b7280;
  margin-bottom: 0.2rem;
  text-transform: uppercase;
  letter-spacing: 0.03em;
}
.logo-input-row {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}
.logo-input-row .nav-link-input {
  flex: 1;
}
.logo-thumb {
  width: 32px;
  height: 32px;
  object-fit: contain;
  border: 1px solid #e5e7eb;
  border-radius: 0.25rem;
  background: #f9fafb;
}
.segmented {
  display: flex;
  border: 1px solid #e5e7eb;
  border-radius: 0.375rem;
  overflow: hidden;
}
.segmented-btn {
  flex: 1;
  padding: 0.25rem 0.4rem;
  font-size: 0.68rem;
  font-weight: 500;
  border: none;
  background: #fff;
  color: #6b7280;
  cursor: pointer;
  text-transform: capitalize;
  transition: all 0.15s;
}
.segmented-btn:not(:last-child) {
  border-right: 1px solid #e5e7eb;
}
.segmented-btn--active {
  background: #eef2ff;
  color: #4338ca;
  font-weight: 600;
}
.segmented-btn:hover:not(.segmented-btn--active) {
  background: #f9fafb;
}
.toggle-row {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  font-size: 0.75rem;
  color: #374151;
}

/* ── Footer editor ────────────────────────────────────────────── */
.footer-label {
  display: block;
  font-size: 0.62rem;
  font-weight: 500;
  color: #6b7280;
  margin-bottom: 0.25rem;
  text-transform: uppercase;
  letter-spacing: 0.03em;
}
.footer-textarea {
  width: 100%;
  padding: 0.45rem;
  border: 1px solid #d1d5db;
  border-radius: 0.375rem;
  font-size: 0.8rem;
  font-family: inherit;
  background: #fff;
  outline: none;
  resize: vertical;
  box-sizing: border-box;
}
.footer-textarea:focus { border-color: #6366f1; }
.footer-note {
  font-size: 0.65rem;
  color: #9ca3af;
  margin: 0.35rem 0 0;
}

/* ── Preview visibility toggles ───────────────────────────────── */
.preview-toggle {
  font-size: 0.62rem;
  font-weight: 500;
  padding: 0.15rem 0.4rem;
  border: 1px solid #e5e7eb;
  border-radius: 0.25rem;
  background: #fff;
  color: #9ca3af;
  cursor: pointer;
  transition: all 0.15s;
}
.preview-toggle.active {
  background: #eef2ff;
  border-color: #c7d2fe;
  color: #4338ca;
}
.preview-toggle:hover { border-color: #a5b4fc; }
.preview-divider {
  width: 1px;
  height: 1rem;
  background: #e5e7eb;
  margin: 0 0.15rem;
  align-self: center;
}

/* ── Section cards ─────────────────────────────────────────────── */
.section-list {
  display: flex;
  flex-direction: column;
  gap: 0.6rem;
  margin-bottom: 1rem;
}

.section-card {
  border: 1px solid #e5e7eb;
  border-radius: 0.5rem;
  background: #fff;
  overflow: hidden;
}

.section-card-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0.4rem 0.6rem;
  background: #f9fafb;
  border-bottom: 1px solid #f3f4f6;
}

.section-type-badge {
  font-size: 0.68rem;
  font-weight: 600;
  color: #4338ca;
  background: #eef2ff;
  padding: 0.1rem 0.4rem;
  border-radius: 0.25rem;
}

.section-card-controls {
  display: flex;
  gap: 0.2rem;
}

.ctrl-btn {
  background: none;
  border: 1px solid transparent;
  border-radius: 0.25rem;
  padding: 0.15rem;
  cursor: pointer;
  color: #6b7280;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 0.9rem;
}
.ctrl-btn:hover:not(:disabled) { background: #f3f4f6; color: #111; }
.ctrl-btn:disabled { opacity: 0.3; cursor: default; }
.ctrl-btn--danger:hover:not(:disabled) { background: #fef2f2; color: #b91c1c; }

/* ── Section fields ────────────────────────────────────────────── */
.section-fields {
  padding: 0.6rem;
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.section-field label {
  display: block;
  font-size: 0.62rem;
  font-weight: 500;
  color: #6b7280;
  margin-bottom: 0.15rem;
  text-transform: uppercase;
  letter-spacing: 0.03em;
}

.section-field input,
.section-field textarea {
  width: 100%;
  padding: 0.3rem 0.45rem;
  border: 1px solid #d1d5db;
  border-radius: 0.25rem;
  font-size: 0.78rem;
  background: #fff;
  outline: none;
  font-family: inherit;
  box-sizing: border-box;
}
.section-field input:focus,
.section-field textarea:focus {
  border-color: #6366f1;
}
.section-toggle {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  font-size: 0.7rem;
  color: #374151;
}
.field-group-label {
  font-size: 0.6rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.06em;
  color: #9ca3af;
  padding-bottom: 0.25rem;
  border-bottom: 1px solid #f3f4f6;
  margin-bottom: 0.25rem;
}

/* ── Add section ───────────────────────────────────────────────── */
.add-section {
  display: flex;
  align-items: center;
  gap: 0.6rem;
  flex-wrap: wrap;
}

.add-section-label {
  font-size: 0.7rem;
  color: #6b7280;
  font-weight: 500;
}

.add-section-types {
  display: flex;
  gap: 0.35rem;
  flex-wrap: wrap;
}

.add-section-btn {
  font-size: 0.68rem;
  padding: 0.25rem 0.5rem;
  border: 1px dashed #d1d5db;
  border-radius: 0.375rem;
  background: #fff;
  color: #4b5563;
  cursor: pointer;
  transition: all 0.15s;
}
.add-section-btn:hover {
  border-color: #6366f1;
  color: #4338ca;
  background: #eef2ff;
}
</style>
