<script setup lang="ts">
import { ref, computed, watch, onMounted } from 'vue'

export interface BgEffectConfig {
  effect: string
  target?: string
  stars?: number
  drift?: string
  speed?: string
  shooting?: boolean
  parallax?: boolean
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
}>(), {
  theme: 'default',
  customCss: '',
  bgEffect: null,
})

const emit = defineEmits<{
  'update:tab': [tab: string]
  'loaded': []
}>()

const BACKEND = import.meta.env.DEV ? 'http://localhost:4444' : ''
const previewRef = ref<HTMLIFrameElement | null>(null)
const activeTab = ref(props.tab || 'blog')

const showHeader = ref(true)
const showBody = ref(true)
const showFooter = ref(true)
const containedBody = ref(false)

const tabs = [
  { key: 'home', label: 'Homepage' },
  { key: 'blog', label: 'Blog Post' },
  { key: 'wiki', label: 'Wiki Page' },
  { key: 'space', label: 'Space Index' },
]

watch(activeTab, (tab) => {
  emit('update:tab', tab)
  renderPreview()
})

// Visibility/contained toggles inject CSS into existing iframe (no rebuild, no flash)
watch([showHeader, showBody, showFooter, containedBody], () => syncVisibilityCSS())

watch(() => props.theme, () => renderPreview())
watch(() => props.customCss, () => renderPreview())
watch(() => props.bgEffect, () => renderPreview(), { deep: true })

onMounted(async () => {
  await fetchBgScripts()
  renderPreview()
})

defineExpose({ previewRef, renderPreview, activeTab, containedBody })

function renderPreview() {
  if (!previewRef.value) return
  const html = buildPage(activeTab.value)
  const blob = new Blob([html], { type: 'text/html' })
  previewRef.value.src = URL.createObjectURL(blob)
}

function buildPage(tab: string): string {
  const themeBase = `${BACKEND}/static/themes/${props.theme}`
  const content = getFixtureContent(tab)

  return `<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <title>Theme Preview</title>
    <link rel="preload" href="${BACKEND}/static/themes/default/fonts/inter-variable.woff2" as="font" type="font/woff2" crossorigin>
    <link rel="stylesheet" href="${BACKEND}/static/themes/default/style.css">
    <script>(()=>{var a=document.documentElement;var b=localStorage.getItem('theme');b&&a.setAttribute('data-theme',b)})()</` + `script>
    ${props.customCss ? '<style>' + props.customCss + '</style>' : ''}
    <style>
    .page-bg { position:fixed; inset:0; z-index:0; background-image:var(--bg-image); background-size:cover; pointer-events:none; }
    ${visibilityCSS()}
    </style>
</head>
<body${tab === 'home' ? ' class="page-home"' : ''}>
    <div class="page-bg" aria-hidden="true"></div>
    <header class="site-header">
    <nav class="site-nav">
        <a href="#" class="site-title">Sample Site</a>
        <ul>
            <li><a href="#">Blog <span class="nav-type">blog</span></a></li>
            <li><a href="#">Knowledge Base <span class="nav-type">wiki</span></a></li>
        </ul>
        <button class="theme-toggle" aria-label="Toggle dark mode">
            <svg id="theme-icon-sun" xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="5"/><line x1="12" y1="1" x2="12" y2="3"/><line x1="12" y1="21" x2="12" y2="23"/><line x1="4.22" y1="4.22" x2="5.64" y2="5.64"/><line x1="18.36" y1="18.36" x2="19.78" y2="19.78"/><line x1="1" y1="12" x2="3" y2="12"/><line x1="21" y1="12" x2="23" y2="12"/><line x1="4.22" y1="19.78" x2="5.64" y2="18.36"/><line x1="18.36" y1="5.64" x2="19.78" y2="4.22"/></svg>
            <svg id="theme-icon-moon" xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z"/></svg>
        </button>
        <button class="search-trigger" aria-label="Search">
            <svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><line x1="21" y1="21" x2="16.65" y2="16.65"/></svg>
            <kbd>Ctrl K</kbd>
        </button>
    </nav>
    </header>
    <main><div class="content-wrap">
${content}
    </div></main>
    <footer class="site-footer"><div class="footer-wrap">
        <p class="footer-title">Sample Site</p>
        <p class="footer-powered">Powered by <a href="https://codeberg.org/sakka">Sakka</a></p>
    </div></footer>
    <script src="${BACKEND}/static/themes/default/theme.js" defer></` + `script>
${buildBgEffectScripts()}
</body>
</html>`
}

function visibilityCSS(): string {
  const rules: string[] = []
  if (!showHeader.value) rules.push('.site-header { display: none !important; }')
  if (!showBody.value) rules.push('main { display: none !important; }')
  if (!showFooter.value) rules.push('.site-footer { display: none !important; }')
  if (containedBody.value) {
    rules.push('main { background: none !important; }')
    rules.push('.content-wrap { background: var(--content-bg); border-radius: var(--content-radius, 0); }')
  }
  return rules.join('\n')
}

/** Inject visibility CSS into existing iframe without rebuilding */
function syncVisibilityCSS() {
  try {
    const doc = previewRef.value?.contentDocument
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

let _effectsScript: string | null = null

async function fetchBgScripts(): Promise<void> {
  if (_effectsScript !== null) return
  try {
    const resp = await fetch('/static/themes/default/sakka-effects.min.js')
    _effectsScript = await resp.text()
  } catch {
    _effectsScript = ''
  }
}

function buildBgEffectScripts(): string {
  const cfg = props.bgEffect
  if (!cfg || cfg.effect === 'none' || !_effectsScript) return ''
  // Inline the effects library + direct createEffect call.
  // Can't use <script src> due to CORS in blob iframes.
  const target = cfg.target || 'body'
  return `<script>${_effectsScript}</` + `script>
<script>
(function() {
  var container = document.querySelector('${target}') || document.body;
  var canvas = document.createElement('canvas');
  canvas.style.cssText = 'position:fixed;inset:0;width:100%;height:100%;z-index:1;pointer-events:none;';
  container.insertBefore(canvas, container.firstChild);
  var cfg = ${JSON.stringify(cfg)};
  cfg.canvas = canvas;
  try { SakkaEffects.createEffect(cfg.effect, cfg).start(); }
  catch(e) { console.warn('Effect error:', e); }
})();
</` + `script>`
}

function getFixtureContent(tab: string): string {
  switch (tab) {
    case 'blog': return FIXTURE_BLOG
    case 'wiki': return FIXTURE_WIKI
    case 'space': return FIXTURE_SPACE
    case 'home': return FIXTURE_HOME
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

const FIXTURE_HOME = `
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
    </section>
    <section class="home-spaces">
        <div class="space-grid">
            <a href="#" class="space-card" data-type="blog">
                <div class="space-card-header"><h2>Blog</h2></div>
                <p class="space-card-desc">Thoughts on technology and design</p>
                <div class="space-card-footer">
                    <span class="space-card-count">12 posts</span>
                    <span class="space-card-type">blog</span>
                </div>
            </a>
            <a href="#" class="space-card" data-type="wiki">
                <div class="space-card-header"><h2>Knowledge Base</h2></div>
                <p class="space-card-desc">Documentation and guides</p>
                <div class="space-card-footer">
                    <span class="space-card-count">24 pages</span>
                    <span class="space-card-type">wiki</span>
                </div>
            </a>
        </div>
    </section>
</div>`
</script>

<template>
  <div class="theme-preview-container">
    <div class="preview-toolbar">
      <div class="preview-tabs">
        <button
          v-for="t in tabs"
          :key="t.key"
          class="preview-tab"
          :class="activeTab === t.key && 'preview-tab-active'"
          @click="activeTab = t.key"
        >
          {{ t.label }}
        </button>
      </div>
      <div class="preview-toggles">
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
        <span class="preview-toggle-sep"></span>
        <button
          class="preview-toggle"
          :class="containedBody && 'preview-toggle-active'"
          title="Contained content width"
          @click="containedBody = !containedBody"
        >
          <div class="i-carbon-fit-to-width text-xs"></div>
        </button>
      </div>
    </div>
    <iframe
      ref="previewRef"
      class="preview-frame"
      @load="emit('loaded')"
    ></iframe>
  </div>
</template>

<style scoped>
.theme-preview-container {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-height: 0;
}
.preview-toolbar {
  display: flex;
  align-items: center;
  background: #f9fafb;
  border-bottom: 1px solid #e5e7eb;
  flex-shrink: 0;
}
.preview-tabs {
  display: flex;
  gap: 0;
  padding: 0 0.75rem;
  flex: 1;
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
  color: #d1d5db;
  cursor: pointer;
  transition: all 0.15s;
}
.preview-toggle:hover { color: #6b7280; background: #f3f4f6; }
.preview-toggle-active { color: #6366f1; }
.preview-toggle-sep {
  width: 1px;
  height: 16px;
  background: #e5e7eb;
  margin: 0 2px;
}
.preview-tab {
  font-size: 0.72rem;
  font-weight: 500;
  padding: 0.5rem 0.75rem;
  border: none;
  background: none;
  color: #6b7280;
  cursor: pointer;
  border-bottom: 2px solid transparent;
  transition: all 0.15s;
}
.preview-tab:hover { color: #374151; }
.preview-tab-active {
  color: #6366f1;
  border-bottom-color: #6366f1;
}
.preview-frame {
  flex: 1;
  width: 100%;
  border: none;
  background: #fff;
}
</style>
