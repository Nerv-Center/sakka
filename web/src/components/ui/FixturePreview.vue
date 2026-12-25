<script setup lang="ts">
import { patchPreview } from '@/composables/previewBridge'
import {
  FIXTURE_BLOG,
  FIXTURE_WIKI,
  FIXTURE_SPACE,
  FIXTURE_HOME_HEAD,
  FIXTURE_HOME_SPACES_FALLBACK,
  AUTH_STYLES,
  FIXTURE_LOGIN,
  FIXTURE_REGISTER,
  FIXTURE_INVITE,
} from './fixtureContent'
import { ref, computed, watch, onMounted } from 'vue'
import { useI18n } from 'vue-i18n'
import PreviewViewport from './PreviewViewport.vue'
import PreviewStatus from './PreviewStatus.vue'

import { domDecoLayers, type DecorationLayer } from '@/types/decoration'
import { mediaDisplayUrl } from '@/composables/useMediaUrls'
import { usePreviewFrame, type PreviewDoc } from '@/composables/usePreviewFrame'

export interface BgEffectConfig {
  effect: string
  target?: string
  stars?: number
  drift?: string
  speed?: string
  shooting?: boolean
  parallax?: boolean
}

export interface BgImageProps {
  url: string       // e.g. 'url(/media/foo.jpg)' or 'none'
  size: string      // cover | contain | auto | custom value
  position: string  // center center, top left, etc.
  repeat: string    // no-repeat | repeat | repeat-x | repeat-y
  attachment: string // scroll | fixed
  opacity: string   // 0–1
  blend: string     // normal | multiply | etc.
}

const props = withDefaults(defineProps<{
  /** Theme slug — used to load CSS from the backend */
  theme?: string
  /** Active tab override */
  tab?: string
  /** Extra CSS injected into the preview page (for layout overrides etc.) */
  customCss?: string
  /** Background effect config for live preview */
  bgEffect?: BgEffectConfig | null
  /** Restrict visible tabs (null = show all) */
  allowedTabs?: string[] | null
  /** Card style for auth pages */
  cardStyle?: string
  /** Decoration layers for live preview */
  decoLayers?: DecorationLayer[]
  /** Background image properties for live preview */
  bgImage?: BgImageProps | null
  /** When true, the consumer drives light/dark externally (e.g. the theme
   *  editor's Light/Dark toggle via syncPreviewMode), so the in-preview header
   *  theme toggle is omitted — a second control would desync from the injected
   *  mode vars. Default false: the toggle is shown and functional. */
  modeControlled?: boolean
  /** Simulate an explicit viewport independently of the editor chrome. */
  viewportControls?: boolean
}>(), {
  theme: 'vanilla-base',
  customCss: '',
  bgEffect: null,
  cardStyle: 'glass-default',
  allowedTabs: null,
  decoLayers: () => [],
  bgImage: null,
  modeControlled: false,
  viewportControls: false,
})

const emit = defineEmits<{
  'update:tab': [tab: string]
  'loaded': []
  'viewport-resize': []
}>()


// --- Double-buffer iframes ---
// Two iframes: one visible (front), one hidden (back).
// Structural changes build into the back iframe, then swap after readiness.
// CSS-only changes inject directly into the front iframe (no rebuild).
const { t } = useI18n()

const iframeA = ref<HTMLIFrameElement | null>(null)
const iframeB = ref<HTMLIFrameElement | null>(null)

const frame = usePreviewFrame({ a: iframeA, b: iframeB })
// Destructure so the template can auto-unwrap these as top-level refs
const { frontIs: frameFrontIs, status: previewStatus, hasPreview } = frame

const activeTab = ref(props.tab || 'blog')

// The home preview's space cards are seeded from the server (the real
// home_spaces.html partial) so they stay byte-identical to production. Cached
// per theme; the home fixture falls back to static markup until/unless this loads.
const homeSpacesHtml = ref('')
let homeSpacesTheme = ''

const showHeader = ref(true)
const showBody = ref(true)
const showFooter = ref(true)
const contentContained = ref(false)

const tabs = [
  { key: 'home', label: 'Homepage' },
  { key: 'blog', label: 'Blog post' },
  { key: 'wiki', label: 'Wiki page' },
  { key: 'space', label: 'Space index' },
  { key: 'cards', label: 'Space cards' },
  { key: 'login', label: 'Login' },
  { key: 'register', label: 'Register' },
  { key: 'invite', label: 'Invitation' },
]

const AUTH_TABS = new Set(['login', 'register', 'invite'])

const filteredTabs = computed(() =>
  props.allowedTabs ? tabs.filter(t => props.allowedTabs!.includes(t.key)) : tabs.filter(t => t.key !== 'cards')
)

watch([() => props.tab, filteredTabs], ([tab, choices]) => {
  const next = tab && choices.some(t => t.key === tab) ? tab
    : choices.some(t => t.key === activeTab.value) ? activeTab.value : choices[0]?.key
  if (next) activeTab.value = next
}, { immediate: true })

// --- Structural changes → double-buffer rebuild ---
watch(activeTab, (tab) => {
  emit('update:tab', tab)
  renderPreview()
})
watch(() => props.theme, () => renderPreview())
watch(() => props.customCss, () => renderPreview())
watch(() => props.bgEffect, () => renderPreview(), { deep: true })
watch(() => props.cardStyle, () => renderPreview())

// --- Decoration layers: structural rebuild only when count/order/URLs change ---
// Property tweaks (opacity, position, size, etc.) use injection for instant feedback.
let prevDecoFingerprint = ''

function decoFingerprint(layers: DecorationLayer[]): string {
  return layers.map(l => `${l.id}:${l.placement}:${l.url}:${l.visible}`).join('|')
}

// The layers with the addresses that show their files here.
const shownDecoLayers = computed(() => props.decoLayers.map(layer => ({ ...layer, url: mediaDisplayUrl(layer.url) })))

watch(shownDecoLayers, (layers) => {
  const fp = decoFingerprint(layers)
  if (fp !== prevDecoFingerprint) {
    prevDecoFingerprint = fp
    renderPreview()
  } else {
    injectDecoStyles()
  }
})

// --- CSS-only changes → inject into live iframe (no rebuild, no flash) ---
watch(() => props.bgImage, () => injectBgStyle(), { deep: true })
watch([showHeader, showBody, showFooter, contentContained], () => syncVisibilityCSS())

onMounted(() => renderPreview())

defineExpose({ previewRef: frame.frontIframe, renderPreview, activeTab, contentContained })

const API_BASE = '/api'

/** Structural rebuild: delegate to the shared double-buffer composable. */
async function renderPreview() {
  const result = await frame.render(async signal => {
    if (activeTab.value === 'home' || activeTab.value === 'cards') await loadHomeSpaces(signal)
    signal.throwIfAborted()
    return buildPage(activeTab.value)
  })
  if (result === 'loaded') emit('loaded')
}

/**
 * Load the home page's spaces section from the server (the real partial against
 * sample spaces) and cache it for the home fixture. Best-effort: any failure
 * leaves the cache empty, and the fixture falls back to static markup — the
 * preview never breaks on this.
 */
async function loadHomeSpaces(signal: AbortSignal) {
  const theme = props.theme
  if (homeSpacesTheme === theme && homeSpacesHtml.value) return
  let html = ''
  try {
    if (theme) {
      const res = await fetch(
        `${API_BASE}/themes/${encodeURIComponent(theme)}/home-spaces-preview`,
        { credentials: 'include', signal },
      )
      if (res.ok) {
        const data: unknown = await res.json()
        if (typeof data === 'object' && data !== null && 'html' in data && typeof data.html === 'string') html = data.html
      }
    }
  } catch { /* Settled failures use the existing static sample. */ }
  // Superseded/expired preparation must not overwrite a newer theme's cache.
  signal.throwIfAborted()
  homeSpacesHtml.value = html
  homeSpacesTheme = theme
}

/** Inject bg image properties into the live front iframe without rebuilding. */
function injectBgStyle() {
  const bg = props.bgImage
  const background: Record<string, string> = !bg || bg.url === 'none' ? { 'background-image': 'none' } : {
    'background-color': 'var(--bg)', 'background-image': bg.url,
    'background-size': bg.size === 'custom' ? 'auto' : bg.size,
    'background-position': bg.position, 'background-repeat': bg.repeat,
    'background-attachment': bg.attachment, opacity: bg.opacity, 'mix-blend-mode': bg.blend,
  }
  patchPreview(frame.frontIframe.value, { background })
}

/** Inject decoration layer styles into the live front iframe without rebuilding. */
function injectDecoStyles() {
  const decorations = domDecoLayers(shownDecoLayers.value).map((layer, i) => {
    const styles: Record<string, string> = {
      'z-index': String(i), opacity: String((layer.opacity ?? 100) / 100),
      'mix-blend-mode': layer.blend || 'normal',
    }
    if (layer.placement === 'wallpaper') {
      Object.assign(styles, {
        'background-image': `url(${layer.url})`, 'background-size': layer.size || 'cover',
        'background-position': layer.position || 'center center',
        'background-repeat': layer.repeat || 'no-repeat', 'background-attachment': layer.attachment || 'scroll',
      })
    } else if (layer.placement === 'floating') {
      Object.assign(styles, { left: `${layer.x ?? 50}%`, top: `${layer.y ?? 50}%`, width: `${layer.width || 300}px`,
        transform: `translate(-50%,-50%) scale(${layer.scale ?? 1}) rotate(${layer.rotate || 0}deg)` })
    }
    return styles
  })
  patchPreview(frame.frontIframe.value, { decorations })
}

function buildPage(tab: string): PreviewDoc {
  const content = getFixtureContent(tab)
  const isAuth = AUTH_TABS.has(tab)

  // headExtra: the inline styles injected into <head> by this surface.
  // The theme stylesheet <link> and theme-init <script> are supplied by
  // buildPreviewDoc inside the composable — do NOT repeat them here.
  const headExtra = [
    props.customCss ? `<style>${props.customCss}</style>` : '',
    `<style>
    .page-bg { position:fixed; inset:0; z-index:0; pointer-events:none; }
    .sakka-deco-container { position:fixed; inset:0; z-index:0; pointer-events:none; }
    .sakka-deco-wallpaper { position:absolute; inset:0; pointer-events:none; }
    .sakka-deco-floating { position:absolute; pointer-events:none; }
    [data-theme="dark"] [data-deco-vis="light"] { display:none; }
    :root:not([data-theme]) [data-deco-vis="dark"], [data-theme="light"] [data-deco-vis="dark"] { display:none; }
    ${visibilityCSS()}
    ${isAuth ? AUTH_STYLES : ''}
    </style>`,
  ].filter(Boolean).join('\n')

  const decoHTML = buildDecoLayersHTML()
  const pageBgStyle = buildPageBgStyle()

  if (isAuth) {
    // Auth pages: no header/nav/footer, just centered card on dark bg; no theme.js
    const body = `${decoHTML}
${content}
${buildBgEffectScripts()}
${buildCardScript()}`
    return { theme: props.theme, body, bodyClass: 'auth-page', headExtra, themeJs: false, title: 'Theme preview' }
  }

  // Normal pages: full site chrome
  const body = `    <div class="page-bg sakka-page" aria-hidden="true"${pageBgStyle ? ` style="${pageBgStyle}"` : ''}></div>
    ${decoHTML}
    <header class="site-header sakka-site-header">
    <nav class="site-nav sakka-site-header-nav">
        <a href="#" class="site-title sakka-site-header-title">Sample Site</a>
        <ul class="sakka-site-header-links">
            <li><a class="sakka-site-header-link" href="#">Blog <span class="nav-type">blog</span></a></li>
            <li><a class="sakka-site-header-link" href="#">Knowledge Base <span class="nav-type">wiki</span></a></li>
        </ul>
        ${props.modeControlled ? '' : `<button id="theme-toggle" class="theme-toggle sakka-site-header-theme-toggle" aria-label="Toggle dark mode">
            <svg id="theme-icon-sun" xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="5"/><line x1="12" y1="1" x2="12" y2="3"/><line x1="12" y1="21" x2="12" y2="23"/><line x1="4.22" y1="4.22" x2="5.64" y2="5.64"/><line x1="18.36" y1="18.36" x2="19.78" y2="19.78"/><line x1="1" y1="12" x2="3" y2="12"/><line x1="21" y1="12" x2="23" y2="12"/><line x1="4.22" y1="19.78" x2="5.64" y2="18.36"/><line x1="18.36" y1="5.64" x2="19.78" y2="4.22"/></svg>
            <svg id="theme-icon-moon" xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z"/></svg>
        </button>`}
        <button class="search-trigger sakka-site-header-search-trigger" aria-label="Search">
            <svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><line x1="21" y1="21" x2="16.65" y2="16.65"/></svg>
            <kbd>Ctrl K</kbd>
        </button>
    </nav>
    </header>
    <main><div class="content-wrap sakka-content">
${content}
    </div></main>
    <footer class="site-footer sakka-site-footer"><div class="footer-wrap">
        <p class="footer-title sakka-site-footer-text">Sample Site</p>
        <p class="footer-powered sakka-site-footer-powered">Powered by <a href="https://codeberg.org/sakka">Sakka</a></p>
    </div></footer>
${buildBgEffectScripts()}`
  return {
    theme: props.theme,
    body,
    bodyClass: tab === 'home' ? 'page-home' : '',
    headExtra,
    themeJs: true,
    title: 'Theme preview',
  }
}

function visibilityCSS(): string {
  const rules: string[] = []
  if (!showHeader.value) rules.push('.sakka-site-header, .site-header { display: none !important; }')
  if (!showBody.value) rules.push('main { display: none !important; }')
  if (!showFooter.value) rules.push('.sakka-site-footer, .site-footer { display: none !important; }')
  if (contentContained.value) {
    rules.push('main { background: transparent !important; }')
    rules.push('.sakka-content, .content-wrap { max-width: 600px !important; margin-left: auto !important; margin-right: auto !important; background: var(--content-bg, var(--bg)); border-radius: var(--content-radius, 8px); padding: 2rem !important; }')
    rules.push('.home-hero { max-width: 600px !important; margin-left: auto !important; margin-right: auto !important; }')
  }
  return rules.join('\n')
}

/** Inject visibility CSS into existing iframe without rebuilding */
function syncVisibilityCSS() {
  patchPreview(frame.frontIframe.value, { styles: { visibility: visibilityCSS() } })
}

function buildCardScript(): string {
  if (!AUTH_TABS.has(activeTab.value)) return ''
  return `<script src="/static/themes/${props.theme}/sakka-cards.min.js"></` + `script>
<script>
(function() {
  var card = document.querySelector('.auth-card');
  if (card && typeof SakkaCards !== 'undefined') {
    SakkaCards.applyCardStyle('${props.cardStyle}', card);
  }
})();
</` + `script>`
}

function buildBgEffectScripts(): string {
  const cfg = props.bgEffect
  if (!cfg || cfg.effect === 'none') return ''
  const target = cfg.target || 'body'
  return `<script src="/static/themes/${props.theme}/sakka-effects.min.js"></` + `script>
<script>
(function() {
  var started = false;
  function init() {
    if (started) return;
    if (window.innerHeight < 200) return; // layout not ready yet
    started = true;
    var container = document.querySelector('${target}') || document.body;
    var canvas = document.createElement('canvas');
    canvas.style.cssText = 'position:fixed;inset:0;width:100%;height:100%;z-index:1;pointer-events:none;';
    container.insertBefore(canvas, container.firstChild);
    var cfg = ${JSON.stringify(cfg)};
    cfg.canvas = canvas;
    try { SakkaEffects.createEffect(cfg.effect, cfg).start(); }
    catch(e) { console.warn('Effect error:', e); }
  }
  // Try immediately, on load, and poll briefly for layout readiness
  init();
  window.addEventListener('load', init);
  var attempts = 0;
  var poll = setInterval(function() {
    if (started || ++attempts > 20) { clearInterval(poll); return; }
    init();
  }, 100);
})();
</` + `script>`
}

function buildPageBgStyle(): string {
  const bg = props.bgImage
  if (!bg || bg.url === 'none') return ''

  return [
    `background-color:var(--bg)`,
    `background-image:${bg.url}`,
    `background-size:${bg.size === 'custom' ? 'auto' : bg.size}`,
    `background-position:${bg.position}`,
    `background-repeat:${bg.repeat}`,
    `background-attachment:${bg.attachment}`,
    `opacity:${bg.opacity}`,
    `mix-blend-mode:${bg.blend}`,
  ].join(';')
}

function buildDecoLayersHTML(): string {
  if (!props.decoLayers || props.decoLayers.length === 0) return ''

  const layerDivs = domDecoLayers(shownDecoLayers.value)
    .map((layer, i) => {
      const vis = `data-deco-vis="${layer.visibility || 'both'}"`
      const url = layer.url

      if (layer.placement === 'wallpaper') {
        const style = [
          `z-index:${i}`,
          `background-image:url(${url})`,
          `background-size:${layer.size || 'cover'}`,
          `background-position:${layer.position || 'center center'}`,
          `background-repeat:${layer.repeat || 'no-repeat'}`,
          `background-attachment:${layer.attachment || 'scroll'}`,
          `opacity:${(layer.opacity ?? 100) / 100}`,
          `mix-blend-mode:${layer.blend || 'normal'}`,
        ].join(';')
        return `<div class="sakka-deco-wallpaper" ${vis} style="${style}"></div>`
      } else if (layer.placement === 'floating') {
        const style = [
          `z-index:${i}`,
          `left:${layer.x ?? 50}%`,
          `top:${layer.y ?? 50}%`,
          `width:${layer.width || 300}px`,
          `transform:translate(-50%,-50%) scale(${layer.scale ?? 1}) rotate(${layer.rotate || 0}deg)`,
          `opacity:${(layer.opacity ?? 100) / 100}`,
          `mix-blend-mode:${layer.blend || 'normal'}`,
        ].join(';')
        return `<div class="sakka-deco-floating" ${vis} style="${style}"><img src="${url}" alt="" style="width:100%;height:auto" draggable="false"></div>`
      } else {
        return ''
      }
    })
    .join('\n')

  return `<div class="sakka-deco-container" aria-hidden="true">\n${layerDivs}\n</div>`
}

function getFixtureContent(tab: string): string {
  switch (tab) {
    case 'blog': return FIXTURE_BLOG
    case 'wiki': return FIXTURE_WIKI
    case 'space': return FIXTURE_SPACE
    case 'home': return fixtureHome()
    case 'cards': return `<section aria-labelledby="sample-spaces-heading"><h1 id="sample-spaces-heading">Space cards</h1>${homeSpacesHtml.value || FIXTURE_HOME_SPACES_FALLBACK}</section>`
    case 'login': return FIXTURE_LOGIN
    case 'register': return FIXTURE_REGISTER
    case 'invite': return FIXTURE_INVITE
    default: return FIXTURE_BLOG
  }
}

// ── Fixture content ──────────────────────────────────────────────

function fixtureHome(): string {
  // Hero + recent-posts are static sample chrome; the spaces section is the
  // server-rendered real partial (homeSpacesHtml) when loaded, else the static
  // fallback. buildPage stays synchronous — the fragment is pre-fetched on
  // theme change / mount, so the home tab always has it ready.
  return `${FIXTURE_HOME_HEAD}\n<h2>Spaces</h2>\n${homeSpacesHtml.value || FIXTURE_HOME_SPACES_FALLBACK}\n</div>`
}
</script>

<template>
  <div class="theme-preview-container" :aria-busy="previewStatus === 'loading'">
    <div class="preview-toolbar">
      <div class="preview-tabs">
        <button
          v-for="tab in filteredTabs"
          :key="tab.key"
          class="preview-tab"
          :class="activeTab === tab.key && 'preview-tab-active'"
          @click="activeTab = tab.key"
        >
          {{ tab.label }}
        </button>
      </div>
      <div class="preview-toggles">
        <template v-if="!AUTH_TABS.has(activeTab)">
          <button
            class="preview-toggle"
            :class="showHeader && 'preview-toggle-active'"
            :title="t('ui.fixturePreview.toggleHeader')"
            @click="showHeader = !showHeader"
          >H</button>
          <button
            class="preview-toggle"
            :class="showBody && 'preview-toggle-active'"
            :title="t('ui.fixturePreview.toggleContent')"
            @click="showBody = !showBody"
          >B</button>
          <button
            class="preview-toggle"
            :class="showFooter && 'preview-toggle-active'"
            :title="t('ui.fixturePreview.toggleFooter')"
            @click="showFooter = !showFooter"
          >F</button>
          <span v-if="!viewportControls" class="preview-toggle-sep"></span>
          <button
            class="preview-toggle"
            :class="contentContained && 'preview-toggle-active'"
            v-if="!viewportControls"
            :title="t('ui.fixturePreview.containedWidth')"
            @click="contentContained = !contentContained"
          >
            <div class="i-carbon-fit-to-width text-xs"></div>
          </button>
        </template>
      </div>
    </div>
    <PreviewViewport :enabled="viewportControls" @resize="emit('viewport-resize')">
    <template #status><PreviewStatus :status="previewStatus" :has-preview="hasPreview" @retry="renderPreview" /></template>
    <iframe
      ref="iframeA"
      title="Page preview"
      sandbox="allow-scripts"
      class="preview-frame"
      :class="{ 'preview-frame-hidden': !hasPreview || frameFrontIs !== 'A' }"
    ></iframe>
    <iframe
      ref="iframeB"
      title="Page preview"
      sandbox="allow-scripts"
      class="preview-frame"
      :class="{ 'preview-frame-hidden': !hasPreview || frameFrontIs !== 'B' }"
    ></iframe>
    </PreviewViewport>
  </div>
</template>

<style scoped>
.theme-preview-container {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
  position: relative;
  min-width: 0;
  container: fixture-preview / inline-size;
}
.preview-toolbar {
  display: flex;
  align-items: center;
  background: var(--admin-bg);
  border-bottom: 1px solid var(--admin-border);
  flex-shrink: 0;
}
.preview-tabs {
  display: flex;
  gap: 0;
  padding: 0 0.75rem;
  flex: 1;
  min-width: 0;
  overflow-x: auto;
  scrollbar-width: thin;
}
.preview-toggles {
  display: flex;
  gap: 2px;
  padding: 0 0.5rem;
}
.preview-toggle {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 26px;
  height: 26px;
  border: none;
  border-radius: 4px;
  background: none;
  color: var(--admin-border);
  cursor: pointer;
  transition: all 0.15s;
}
.preview-toggle:hover { color: var(--admin-muted); background: var(--admin-bg); }
.preview-toggle-active { color: var(--admin-accent); }
.preview-toggle-sep {
  width: 1px;
  height: 16px;
  background: var(--admin-border);
  margin: 0 2px;
}
.preview-tab {
  flex: 0 0 auto;
  white-space: nowrap;
  font-size: 0.72rem;
  font-weight: 500;
  padding: 0.5rem 0.75rem;
  border: none;
  background: none;
  color: var(--admin-muted);
  cursor: pointer;
  border-bottom: 2px solid transparent;
  transition: all 0.15s;
}
.preview-tab:hover { color: var(--admin-fg); }
/* The tab strip scrolls, which clips what overflows it, so the focus ring is drawn inside the tab. */
.preview-tab:focus-visible { outline-offset: -2px; }
.preview-tab-active {
  color: var(--admin-accent);
  border-bottom-color: var(--admin-accent);
}
.preview-frame {
  flex: 1;
  width: 100%;
  border: none;
  background: var(--admin-bg);
}
.preview-frame-hidden {
  position: absolute;
  visibility: hidden;
  pointer-events: none;
}
@container fixture-preview (max-width: 36rem) {
  .preview-toolbar { flex-wrap: wrap; }
  .preview-tabs { flex-basis: 100%; padding: 0 .25rem; }
  .preview-tab { min-height: 2.75rem; }
  .preview-toggles { padding: .25rem .5rem; }
  .preview-toggle { width: 2.75rem; height: 2.75rem; }
}
</style>
