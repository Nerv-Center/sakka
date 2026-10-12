<script setup lang="ts">
import { ref, computed, watch, onMounted } from 'vue'
import PreviewViewport from './PreviewViewport.vue'

import { domDecoLayers, type DecorationLayer } from '@/types/decoration'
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
// Structural changes build into the back iframe, then swap on load.
// CSS-only changes inject directly into the front iframe (no rebuild).
const iframeA = ref<HTMLIFrameElement | null>(null)
const iframeB = ref<HTMLIFrameElement | null>(null)

const frame = usePreviewFrame({ a: iframeA, b: iframeB })
// Destructure so the template can auto-unwrap these as top-level refs
const { frontIs: frameFrontIs } = frame

const activeTab = ref(props.tab || 'blog')

// The home preview's space cards are seeded from the server (the real
// home_spaces.html partial) so they stay byte-identical to production. Cached
// per theme; the home fixture falls back to static markup until/unless this loads.
const homeSpacesHtml = ref('')

const showHeader = ref(true)
const showBody = ref(true)
const showFooter = ref(true)
const contentContained = ref(false)

const tabs = [
  { key: 'home', label: 'Homepage' },
  { key: 'blog', label: 'Blog Post' },
  { key: 'wiki', label: 'Wiki Page' },
  { key: 'space', label: 'Space Index' },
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
watch(() => props.theme, async () => { await loadHomeSpaces(); renderPreview() })
watch(() => props.customCss, () => renderPreview())
watch(() => props.bgEffect, () => renderPreview(), { deep: true })
watch(() => props.cardStyle, () => renderPreview())

// --- Decoration layers: structural rebuild only when count/order/URLs change ---
// Property tweaks (opacity, position, size, etc.) use injection for instant feedback.
let prevDecoFingerprint = ''

function decoFingerprint(layers: DecorationLayer[]): string {
  return layers.map(l => `${l.id}:${l.placement}:${l.url}:${l.visible}`).join('|')
}

watch(() => props.decoLayers, (layers) => {
  const fp = decoFingerprint(layers)
  if (fp !== prevDecoFingerprint) {
    prevDecoFingerprint = fp
    renderPreview()
  } else {
    injectDecoStyles()
  }
}, { deep: true })

// --- CSS-only changes → inject into live iframe (no rebuild, no flash) ---
watch(() => props.bgImage, () => injectBgStyle(), { deep: true })
watch([showHeader, showBody, showFooter, contentContained], () => syncVisibilityCSS())

onMounted(async () => {
  await loadHomeSpaces()
  renderPreview()
})

defineExpose({ previewRef: frame.frontIframe, renderPreview, activeTab, contentContained })

const API_BASE = '/api'

/** Structural rebuild: delegate to the shared double-buffer composable. */
async function renderPreview() {
  await frame.render(buildPage(activeTab.value))
  emit('loaded')
}

/**
 * Load the home page's spaces section from the server (the real partial against
 * sample spaces) and cache it for the home fixture. Best-effort: any failure
 * leaves the cache empty, and the fixture falls back to static markup — the
 * preview never breaks on this.
 */
async function loadHomeSpaces() {
  if (!props.theme) { homeSpacesHtml.value = ''; return }
  try {
    const res = await fetch(
      `${API_BASE}/themes/${encodeURIComponent(props.theme)}/home-spaces-preview`,
      { credentials: 'include' },
    )
    if (!res.ok) { homeSpacesHtml.value = ''; return }
    const data = await res.json()
    homeSpacesHtml.value = typeof data?.html === 'string' ? data.html : ''
  } catch {
    homeSpacesHtml.value = ''
  }
}

/** Inject bg image properties into the live front iframe without rebuilding. */
function injectBgStyle() {
  try {
    const doc = frame.frontIframe.value?.contentDocument
    if (!doc) return
    const pageBg = doc.querySelector('.page-bg') as HTMLElement | null
    if (!pageBg) return

    const bg = props.bgImage
    if (!bg || bg.url === 'none') {
      pageBg.style.backgroundImage = 'none'
      return
    }

    pageBg.style.backgroundColor = 'var(--bg)'
    pageBg.style.backgroundImage = bg.url
    pageBg.style.backgroundSize = bg.size === 'custom' ? 'auto' : bg.size
    pageBg.style.backgroundPosition = bg.position
    pageBg.style.backgroundRepeat = bg.repeat
    pageBg.style.backgroundAttachment = bg.attachment
    pageBg.style.opacity = bg.opacity
    pageBg.style.mixBlendMode = bg.blend
  } catch { /* iframe not ready */ }
}

/** Inject decoration layer styles into the live front iframe without rebuilding. */
function injectDecoStyles() {
  try {
    const doc = frame.frontIframe.value?.contentDocument
    if (!doc) return
    const container = doc.querySelector('.sakka-deco-container')
    if (!container) return

    const layerEls = container.querySelectorAll('.sakka-deco-wallpaper, .sakka-deco-floating') as NodeListOf<HTMLElement>
    // Same set + order as buildDecoLayersHTML emits — grain produces no deco
    // div, so it must not shift the element/layer index pairing here.
    const visibleLayers = domDecoLayers(props.decoLayers)

    for (let i = 0; i < layerEls.length && i < visibleLayers.length; i++) {
      const el = layerEls[i]!
      const layer = visibleLayers[i]!

      el.style.zIndex = String(i)
      el.style.opacity = String((layer.opacity ?? 100) / 100)
      el.style.mixBlendMode = layer.blend || 'normal'

      if (layer.placement === 'wallpaper') {
        el.style.backgroundImage = `url(${layer.url})`
        el.style.backgroundSize = layer.size || 'cover'
        el.style.backgroundPosition = layer.position || 'center center'
        el.style.backgroundRepeat = layer.repeat || 'no-repeat'
        el.style.backgroundAttachment = layer.attachment || 'scroll'
      } else if (layer.placement === 'floating') {
        el.style.left = `${layer.x ?? 50}%`
        el.style.top = `${layer.y ?? 50}%`
        el.style.width = `${layer.width || 300}px`
        el.style.transform = `translate(-50%,-50%) scale(${layer.scale ?? 1}) rotate(${layer.rotate || 0}deg)`
      }
    }
  } catch { /* iframe not ready */ }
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
    return { theme: props.theme, body, bodyClass: 'auth-page', headExtra, themeJs: false, title: 'Theme Preview' }
  }

  // Normal pages: full site chrome
  const body = `    <div class="page-bg sakka-page" aria-hidden="true"${pageBgStyle ? ` style="${pageBgStyle}"` : ''}></div>
    ${decoHTML}
    <header class="site-header sakka-site-header">
    <nav class="site-nav">
        <a href="#" class="site-title">Sample Site</a>
        <ul>
            <li><a href="#">Blog <span class="nav-type">blog</span></a></li>
            <li><a href="#">Knowledge Base <span class="nav-type">wiki</span></a></li>
        </ul>
        ${props.modeControlled ? '' : `<button id="theme-toggle" class="theme-toggle" aria-label="Toggle dark mode">
            <svg id="theme-icon-sun" xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="5"/><line x1="12" y1="1" x2="12" y2="3"/><line x1="12" y1="21" x2="12" y2="23"/><line x1="4.22" y1="4.22" x2="5.64" y2="5.64"/><line x1="18.36" y1="18.36" x2="19.78" y2="19.78"/><line x1="1" y1="12" x2="3" y2="12"/><line x1="21" y1="12" x2="23" y2="12"/><line x1="4.22" y1="19.78" x2="5.64" y2="18.36"/><line x1="18.36" y1="5.64" x2="19.78" y2="4.22"/></svg>
            <svg id="theme-icon-moon" xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z"/></svg>
        </button>`}
        <button class="search-trigger" aria-label="Search">
            <svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><line x1="21" y1="21" x2="16.65" y2="16.65"/></svg>
            <kbd>Ctrl K</kbd>
        </button>
    </nav>
    </header>
    <main><div class="content-wrap sakka-content">
${content}
    </div></main>
    <footer class="site-footer sakka-site-footer"><div class="footer-wrap">
        <p class="footer-title">Sample Site</p>
        <p class="footer-powered">Powered by <a href="https://codeberg.org/sakka">Sakka</a></p>
    </div></footer>
${buildBgEffectScripts()}`
  return {
    theme: props.theme,
    body,
    bodyClass: tab === 'home' ? 'page-home' : '',
    headExtra,
    themeJs: true,
    title: 'Theme Preview',
  }
}

function visibilityCSS(): string {
  const rules: string[] = []
  if (!showHeader.value) rules.push('.site-header { display: none !important; }')
  if (!showBody.value) rules.push('main { display: none !important; }')
  if (!showFooter.value) rules.push('.site-footer { display: none !important; }')
  if (contentContained.value) {
    rules.push('main { background: transparent !important; }')
    rules.push('.content-wrap { max-width: 600px !important; margin-left: auto !important; margin-right: auto !important; background: var(--content-bg, var(--bg)); border-radius: var(--content-radius, 8px); padding: 2rem !important; }')
    rules.push('.home-hero { max-width: 600px !important; margin-left: auto !important; margin-right: auto !important; }')
  }
  return rules.join('\n')
}

/** Inject visibility CSS into existing iframe without rebuilding */
function syncVisibilityCSS() {
  try {
    const doc = frame.frontIframe.value?.contentDocument
    if (!doc) return
    let style = doc.getElementById('sakka-visibility')
    if (!style) {
      style = doc.createElement('style')
      style.id = 'sakka-visibility'
      doc.head.appendChild(style)
    }
    style.textContent = visibilityCSS()
  } catch { /* iframe not ready */ }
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

  const layerDivs = domDecoLayers(props.decoLayers)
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

const FIXTURE_BLOG = `
<article class="post">
    <header class="post-header">
        <nav class="breadcrumb">
            <a href="#">Blog</a> <span class="sep">/</span>
            <a href="#">Tutorials</a>
        </nav>
        <h1>Getting Started with Web Development</h1>
        <div class="post-meta">
            <time>March 15, 2026</time>
            <span class="read-time">8 min read</span>
        </div>
        <div class="tags">
            <a href="#" class="tag">tutorial</a>
            <a href="#" class="tag">web</a>
            <a href="#" class="tag">beginner</a>
        </div>
    </header>
    <div class="post-body">
        <p>Web development is one of the most rewarding skills you can learn. Whether you're building a personal blog, a portfolio site, or a full web application, understanding the fundamentals gives you the power to bring ideas to life.</p>

        <h2>Setting Up Your Environment</h2>
        <p>Before writing any code, you'll need a few tools. A good text editor is essential — most developers use <strong>VS Code</strong>, but any editor that supports syntax highlighting will work.</p>

        <blockquote>
            <p>"The best time to start learning web development was yesterday. The second best time is now."</p>
        </blockquote>

        <h2>HTML: The Structure</h2>
        <p>HTML (HyperText Markup Language) provides the skeleton of every web page. Here's a simple example:</p>
        <pre><code>&lt;!DOCTYPE html&gt;
&lt;html&gt;
  &lt;head&gt;
    &lt;title&gt;My First Page&lt;/title&gt;
  &lt;/head&gt;
  &lt;body&gt;
    &lt;h1&gt;Hello, World!&lt;/h1&gt;
    &lt;p&gt;This is my first web page.&lt;/p&gt;
  &lt;/body&gt;
&lt;/html&gt;</code></pre>

        <h2>CSS: The Style</h2>
        <p>CSS (Cascading Style Sheets) controls how your HTML looks. You can change colors, fonts, spacing, and layout with just a few lines:</p>

        <ul>
            <li><strong>Colors</strong> — Use hex codes, RGB, or named colors</li>
            <li><strong>Typography</strong> — Control font family, size, weight, and line height</li>
            <li><strong>Layout</strong> — Flexbox and Grid make complex layouts simple</li>
        </ul>

        <h2>JavaScript: The Behavior</h2>
        <p>JavaScript brings your pages to life. It handles user interactions, fetches data from servers, and updates the page dynamically. Here's a simple example:</p>
        <pre><code>document.querySelector('button').addEventListener('click', () => {
  alert('You clicked the button!')
})</code></pre>

        <h3>Key Concepts</h3>
        <ol>
            <li>Variables and data types</li>
            <li>Functions and scope</li>
            <li>DOM manipulation</li>
            <li>Async programming with Promises</li>
        </ol>

        <p>With these three technologies — HTML, CSS, and JavaScript — you have everything you need to build modern web applications. The journey of a thousand sites begins with a single <code>&lt;div&gt;</code>.</p>
    </div>
    <nav class="post-nav" aria-label="Post navigation">
        <a href="#" class="post-nav-prev">&larr; Introduction to Programming</a>
        <a href="#" class="post-nav-next">Advanced CSS Techniques &rarr;</a>
    </nav>
</article>`

const FIXTURE_WIKI = `
<div class="wiki-layout">
    <aside class="wiki-sidebar">
        <p class="wiki-sidebar-title">Getting Started</p>
        <ul class="wiki-tree">
            <li><a href="#" class="active">Installation</a></li>
            <li><a href="#">Configuration</a></li>
            <li><a href="#">First Steps</a></li>
        </ul>
        <p class="wiki-sidebar-title">Guides</p>
        <ul class="wiki-tree">
            <li><a href="#">Writing Content</a></li>
            <li><a href="#">Media Management</a></li>
            <li><a href="#">Customizing Themes</a>
                <ul class="subtree">
                    <li><a href="#">Colors</a></li>
                    <li><a href="#">Typography</a></li>
                    <li><a href="#">Layout</a></li>
                </ul>
            </li>
        </ul>
        <p class="wiki-sidebar-title">Reference</p>
        <ul class="wiki-tree">
            <li><a href="#">API Reference</a></li>
            <li><a href="#">CLI Commands</a></li>
            <li><a href="#">Configuration Options</a></li>
        </ul>
    </aside>
    <div class="wiki-content">
        <nav class="wiki-breadcrumb">
            <a href="#">Knowledge Base</a>
            <span class="sep">/</span>
            <a href="#">Getting Started</a>
            <span class="sep">/</span>
            <span>Installation</span>
        </nav>
        <h1 class="wiki-page-title">Installation</h1>
        <div class="post-body">
            <p>This guide walks you through installing and setting up the application on your system. The process takes about 5 minutes.</p>

            <h2>Prerequisites</h2>
            <p>Before installing, make sure you have the following:</p>
            <ul>
                <li>A modern operating system (Windows 10+, macOS 12+, or Linux)</li>
                <li>At least 512 MB of free disk space</li>
                <li>An internet connection for the initial setup</li>
            </ul>

            <h2>Download</h2>
            <p>Download the latest release from the <a href="#">releases page</a>. Choose the binary for your platform:</p>
            <table>
                <thead>
                    <tr><th>Platform</th><th>Architecture</th><th>Download</th></tr>
                </thead>
                <tbody>
                    <tr><td>Windows</td><td>x86_64</td><td><a href="#">sakka-windows-x64.zip</a></td></tr>
                    <tr><td>macOS</td><td>Apple Silicon</td><td><a href="#">sakka-macos-arm64.tar.gz</a></td></tr>
                    <tr><td>Linux</td><td>x86_64</td><td><a href="#">sakka-linux-x64.tar.gz</a></td></tr>
                </tbody>
            </table>

            <h2>Quick Start</h2>
            <p>After downloading, extract the archive and run the init command:</p>
            <pre><code>sakka init my-site
cd my-site
sakka serve</code></pre>
            <p>Open <code>http://localhost:4444</code> in your browser. You should see the default homepage.</p>

            <h2>Next Steps</h2>
            <p>Now that you have a running site, check out the <a href="#">Configuration</a> guide to customize your setup, or jump straight to <a href="#">Writing Content</a> to start creating posts.</p>
        </div>
    </div>
</div>`

const FIXTURE_SPACE = `
<div class="home">
    <h1>Blog</h1>
    <p class="site-description">Thoughts on technology, design, and building for the web.</p>
    <div class="post-cards">
        <article class="post-card">
            <div class="post-card-body">
                <h3><a href="#">Getting Started with Web Development</a></h3>
                <div class="post-card-meta">
                    <time>Mar 15, 2026</time>
                    <span class="read-time">8 min</span>
                </div>
                <p>Web development is one of the most rewarding skills you can learn.</p>
            </div>
        </article>
        <article class="post-card">
            <div class="post-card-body">
                <h3><a href="#">Advanced CSS Techniques</a></h3>
                <div class="post-card-meta">
                    <time>Mar 12, 2026</time>
                    <span class="read-time">12 min</span>
                </div>
                <p>Take your stylesheets to the next level with modern CSS features.</p>
            </div>
        </article>
        <article class="post-card">
            <div class="post-card-body">
                <h3><a href="#">Building REST APIs</a></h3>
                <div class="post-card-meta">
                    <time>Mar 10, 2026</time>
                    <span class="read-time">6 min</span>
                </div>
                <p>A practical guide to designing and implementing RESTful APIs.</p>
            </div>
        </article>
        <article class="post-card">
            <div class="post-card-body">
                <h3><a href="#">Introduction to Rust</a></h3>
                <div class="post-card-meta">
                    <time>Mar 8, 2026</time>
                    <span class="read-time">10 min</span>
                </div>
                <p>Why Rust is gaining popularity and how to get started with it.</p>
            </div>
        </article>
        <article class="post-card">
            <div class="post-card-body">
                <h3><a href="#">The Art of Code Review</a></h3>
                <div class="post-card-meta">
                    <time>Mar 5, 2026</time>
                    <span class="read-time">5 min</span>
                </div>
                <p>How to give and receive code reviews that actually improve code quality.</p>
            </div>
        </article>
    </div>
</div>`

const FIXTURE_HOME_HEAD = `
<div class="home">
    <section class="home-hero">
        <div class="home-hero-inner">
            <h1>Welcome to Sample Site</h1>
            <p class="home-hero-subtitle">A place for ideas, tutorials, and documentation.</p>
            <a href="#" class="home-hero-cta">Browse Posts</a>
        </div>
    </section>
    <section class="home-recent-posts">
        <h2>Recent Posts</h2>
        <div class="post-cards">
            <article class="post-card">
                <div class="post-card-body">
                    <h3><a href="#">Getting Started with Web Development</a></h3>
                    <div class="post-card-meta">
                        <time>Mar 15, 2026</time>
                        <span class="post-card-space">Blog</span>
                    </div>
                    <p>Web development is one of the most rewarding skills you can learn.</p>
                </div>
            </article>
            <article class="post-card">
                <div class="post-card-body">
                    <h3><a href="#">Advanced CSS Techniques</a></h3>
                    <div class="post-card-meta">
                        <time>Mar 12, 2026</time>
                        <span class="post-card-space">Blog</span>
                    </div>
                    <p>Take your stylesheets to the next level with modern CSS features.</p>
                </div>
            </article>
            <article class="post-card">
                <div class="post-card-body">
                    <h3><a href="#">Installation Guide</a></h3>
                    <div class="post-card-meta">
                        <time>Mar 10, 2026</time>
                        <span class="post-card-space">Wiki</span>
                    </div>
                    <p>Get up and running in under 5 minutes with this quick start guide.</p>
                </div>
            </article>
        </div>
    </section>`

// Static fallback for the spaces section — used only until the server fragment
// (the real home_spaces.html partial) loads, or if it is unavailable. Keep this
// on the universal card contract so the fallback render is faithful too.
const FIXTURE_HOME_SPACES_FALLBACK = `
    <section class="home-spaces">
        <div class="space-grid space-grid--dominant">
            <a href="#" class="space-card sakka-card space-card--dominant" data-type="blog" data-archetype="dominant">
                <span class="card-body" data-face="none">
                    <span class="card-nameplate" data-mono="B"><span class="card-nameplate-text">Blog</span><span class="card-nameplate-tagline">Thoughts on technology and design</span></span>
                </span>
                <span class="card-title" data-source="name">Blog</span>
                <span class="card-desc" data-source="description">Thoughts on technology and design</span>
                <span class="card-footer" data-source="post_count">12 posts</span>
                <span class="card-footer" data-source="space_type">blog</span>
            </a>
            <a href="#" class="space-card sakka-card space-card--dominant" data-type="wiki" data-archetype="dominant">
                <span class="card-body" data-face="none">
                    <span class="card-nameplate" data-mono="K"><span class="card-nameplate-text">Knowledge Base</span><span class="card-nameplate-tagline">Documentation and guides</span></span>
                </span>
                <span class="card-title" data-source="name">Knowledge Base</span>
                <span class="card-desc" data-source="description">Documentation and guides</span>
                <span class="card-footer" data-source="post_count">24 pages</span>
                <span class="card-footer" data-source="space_type">wiki</span>
            </a>
        </div>
    </section>`

function fixtureHome(): string {
  // Hero + recent-posts are static sample chrome; the spaces section is the
  // server-rendered real partial (homeSpacesHtml) when loaded, else the static
  // fallback. buildPage stays synchronous — the fragment is pre-fetched on
  // theme change / mount, so the home tab always has it ready.
  return `${FIXTURE_HOME_HEAD}\n<h2>Spaces</h2>\n${homeSpacesHtml.value || FIXTURE_HOME_SPACES_FALLBACK}\n</div>`
}

const AUTH_STYLES = `
    .auth-page {
      background: #0a0a0a; color: #fff; min-height: 100vh;
      display: flex; align-items: center; justify-content: center;
      font-family: 'Inter', ui-sans-serif, system-ui, sans-serif;
    }
    .auth-card {
      position: relative; z-index: 2; width: 380px; max-width: 90vw;
      background: var(--content-bg, var(--card-bg));
      border: 1px solid var(--border);
      border-radius: var(--content-radius, 0);
      padding: 2rem; text-align: center;
      color: var(--fg);
    }
    .auth-card .brand { font-size: 1.3rem; font-weight: 700; margin-bottom: 0.3rem; }
    .auth-card .subtitle { font-size: 0.8rem; color: var(--muted); margin-bottom: 1.5rem; }
    .auth-card .field { margin-bottom: 0.75rem; text-align: left; }
    .auth-card label { display: block; font-size: 0.7rem; font-weight: 500; color: var(--muted); margin-bottom: 0.3rem; }
    .auth-card input {
      width: 100%; padding: 0.55rem 0.65rem; font-size: 0.8rem;
      background: var(--code-bg); border: 1px solid var(--border);
      border-radius: 6px; color: var(--fg); outline: none;
    }
    .auth-card input:focus { border-color: var(--accent); }
    .auth-card .btn {
      display: block; width: 100%; padding: 0.65rem; margin-top: 1rem;
      font-size: 0.85rem; font-weight: 600; border: none; border-radius: 6px;
      cursor: pointer; transition: background 0.15s;
    }
    .auth-card .btn-primary { background: var(--accent); color: #fff; }
    .auth-card .btn-outline {
      background: transparent; border: 1px solid var(--border); color: var(--fg);
      margin-top: 0.5rem;
    }
    .auth-card .divider {
      display: flex; align-items: center; gap: 0.75rem; margin: 1rem 0;
      font-size: 0.7rem; color: var(--muted);
    }
    .auth-card .divider::before, .auth-card .divider::after {
      content: ''; flex: 1; height: 1px; background: var(--border);
    }
    .auth-card .logo {
      width: 56px; height: 56px; margin: 0 auto 0.75rem;
      background: var(--code-bg); border: 1px solid var(--border);
      border-radius: 12px; display: flex; align-items: center; justify-content: center;
      font-size: 1.5rem; font-weight: 700; color: var(--fg);
    }
    .auth-card .role-section {
      background: var(--code-bg); border: 1px solid var(--border);
      padding: 0.75rem; margin: 1rem 0; text-align: left; border-radius: 4px;
    }
    .auth-card .role-label { font-size: 0.6rem; text-transform: uppercase; letter-spacing: 0.08em; color: var(--muted); margin-bottom: 0.3rem; }
    .auth-card .role-badge {
      display: inline-block; padding: 0.1rem 0.4rem; font-size: 0.65rem; font-weight: 600;
      text-transform: uppercase; background: var(--code-bg); color: var(--muted);
      border: 1px solid var(--border);
    }
    .auth-card .expiry { font-size: 0.65rem; color: var(--muted); margin-top: 0.75rem; }
    .auth-card .link { font-size: 0.75rem; color: var(--accent); text-decoration: none; }
`

const FIXTURE_LOGIN = `
<div class="auth-card">
    <div class="logo">S</div>
    <div class="brand">Sakka</div>
    <div class="subtitle">Sign in to continue</div>
    <button class="btn btn-outline">Sign in with passkey</button>
    <div class="divider">or</div>
    <div class="field">
        <label>Username</label>
        <input type="text" placeholder="admin" />
    </div>
    <div class="field">
        <label>Password</label>
        <input type="password" value="password123" />
    </div>
    <button class="btn btn-primary">Sign in</button>
</div>`

const FIXTURE_REGISTER = `
<div class="auth-card">
    <div class="logo">S</div>
    <div class="brand">Sakka</div>
    <div class="subtitle">Create your account</div>
    <div class="field">
        <label>Username</label>
        <input type="text" />
    </div>
    <div class="field">
        <label>Password</label>
        <input type="password" />
    </div>
    <button class="btn btn-primary">Create account</button>
    <p style="margin-top:0.75rem"><a href="#" class="link">Already have an account? Sign in</a></p>
</div>`

const FIXTURE_INVITE = `
<div class="auth-card">
    <div style="font-size:0.7rem;color:rgba(255,255,255,0.4);margin-bottom:1.25rem">You've been invited to join</div>
    <div class="logo">S</div>
    <div class="brand">Sakka Blog</div>
    <div class="subtitle">A place for ideas, tutorials, and documentation.</div>
    <div class="role-section">
        <div class="role-label">You're invited as</div>
        <div class="role-badge">Editor</div>
    </div>
    <button class="btn btn-primary" style="border:1px solid rgba(255,255,255,0.15);background:rgba(255,255,255,0.06)">Accept Invitation</button>
    <div class="expiry">Expires in 2 days, 14 hours</div>
</div>`
</script>

<template>
  <div class="theme-preview-container">
    <div class="preview-toolbar">
      <div class="preview-tabs">
        <button
          v-for="t in filteredTabs"
          :key="t.key"
          class="preview-tab"
          :class="activeTab === t.key && 'preview-tab-active'"
          @click="activeTab = t.key"
        >
          {{ t.label }}
        </button>
      </div>
      <div class="preview-toggles">
        <template v-if="!AUTH_TABS.has(activeTab)">
          <button
            class="preview-toggle"
            :class="showHeader && 'preview-toggle-active'"
            title="Toggle header"
            @click="showHeader = !showHeader"
          >H</button>
          <button
            class="preview-toggle"
            :class="showBody && 'preview-toggle-active'"
            title="Toggle content"
            @click="showBody = !showBody"
          >B</button>
          <button
            class="preview-toggle"
            :class="showFooter && 'preview-toggle-active'"
            title="Toggle footer"
            @click="showFooter = !showFooter"
          >F</button>
          <span v-if="!viewportControls" class="preview-toggle-sep"></span>
          <button
            class="preview-toggle"
            :class="contentContained && 'preview-toggle-active'"
            v-if="!viewportControls"
            title="Contained content width"
            @click="contentContained = !contentContained"
          >
            <div class="i-carbon-fit-to-width text-xs"></div>
          </button>
        </template>
      </div>
    </div>
    <PreviewViewport :enabled="viewportControls" @resize="emit('viewport-resize')">
    <iframe
      ref="iframeA"
      title="Page preview"
      class="preview-frame"
      :class="{ 'preview-frame-hidden': frameFrontIs !== 'A' }"
    ></iframe>
    <iframe
      ref="iframeB"
      title="Page preview"
      class="preview-frame"
      :class="{ 'preview-frame-hidden': frameFrontIs !== 'B' }"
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
