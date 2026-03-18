<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { getHomeSections, updateHomeSections, previewHomeSections, listSpaces, listAllPosts } from '@/api/client'
import type { SpaceInfo, PostEntry } from '@/api/types'
import { usePageLoad } from '@/composables/usePageLoad'
import { useSaveState } from '@/composables/useSaveState'

const { saving, saveStatus, error, save: doSave } = useSaveState()

type Section = Record<string, unknown>
type SectionTypeDef = { name: string; label: string; fields: { name: string; label: string; field_type: string; default?: unknown }[] }

const sections = ref<Section[]>([])
const original = ref('')
const sectionTypes = ref<SectionTypeDef[]>([])

// Page-level toggles
const showHeader = ref(true)
const showFooter = ref(true)

// Data for client-side preview rendering
const spacesData = ref<SpaceInfo[]>([])
const postsData = ref<PostEntry[]>([])

const isDirty = computed(() => JSON.stringify(sections.value) !== original.value
  || showHeader.value !== originalToggles.header
  || showFooter.value !== originalToggles.footer)
const originalToggles = { header: true, footer: true }

const { loading } = usePageLoad(async () => {
  const [data, spaces, posts] = await Promise.all([
    getHomeSections(),
    listSpaces(),
    listAllPosts(),
  ])
  sections.value = data.sections
  sectionTypes.value = data.types
  original.value = JSON.stringify(data.sections)
  spacesData.value = spaces
  postsData.value = posts.sort((a, b) => (b.date || '').localeCompare(a.date || ''))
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
  if (def) {
    for (const f of def.fields) {
      if (f.default !== undefined) sec[f.name] = JSON.parse(JSON.stringify(f.default))
    }
  }
  sections.value.push(sec)
}

function removeSection(index: number) {
  sections.value.splice(index, 1)
}

function moveUp(index: number) {
  if (index <= 0) return
  const arr = sections.value
  ;[arr[index - 1], arr[index]] = [arr[index], arr[index - 1]]
}

function moveDown(index: number) {
  if (index >= sections.value.length - 1) return
  const arr = sections.value
  ;[arr[index], arr[index + 1]] = [arr[index + 1], arr[index]]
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
const BACKEND = import.meta.env.DEV ? 'http://localhost:4444' : ''

// Auto-update preview when sections or toggles change
watch(sections, () => renderClientPreview(), { deep: true })
watch([showHeader, showFooter], () => renderClientPreview())

function renderClientPreview() {
  if (!previewRef.value) return
  const html = buildPreviewPage()
  const blob = new Blob([html], { type: 'text/html' })
  previewRef.value.src = URL.createObjectURL(blob)
}

async function renderServerPreview() {
  previewLoading.value = true
  try {
    await previewHomeSections(sections.value)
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
    await updateHomeSections(sections.value)
    original.value = JSON.stringify(sections.value)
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

  const headerHtml = showHeader.value ? `
    <header class="site-header">
    <nav class="site-nav">
        <a href="#" class="site-title">Homepage Preview</a>
        <button class="theme-toggle" aria-label="Toggle dark mode">
            <svg id="theme-icon-sun" xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="5"/><line x1="12" y1="1" x2="12" y2="3"/><line x1="12" y1="21" x2="12" y2="23"/><line x1="4.22" y1="4.22" x2="5.64" y2="5.64"/><line x1="18.36" y1="18.36" x2="19.78" y2="19.78"/><line x1="1" y1="12" x2="3" y2="12"/><line x1="21" y1="12" x2="23" y2="12"/><line x1="4.22" y1="19.78" x2="5.64" y2="18.36"/><line x1="18.36" y1="5.64" x2="19.78" y2="4.22"/></svg>
            <svg id="theme-icon-moon" xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z"/></svg>
        </button>
    </nav>
    </header>` : ''

  const footerHtml = showFooter.value ? `
    <footer class="site-footer"><div class="footer-wrap">
        <p class="footer-title">Homepage Preview</p>
        <p class="footer-powered">Powered by <a href="https://codeberg.org/sakka">Sakka</a></p>
    </div></footer>` : ''

  return `<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <title>Homepage Preview</title>
    <link rel="preload" href="${BACKEND}/static/themes/default/fonts/inter-variable.woff2" as="font" type="font/woff2" crossorigin>
    <link rel="stylesheet" href="${BACKEND}/static/themes/default/style.css">
    <script>(()=>{var a=document.documentElement;var b=localStorage.getItem('theme');b&&a.setAttribute('data-theme',b)})()</` + `script>
</head>
<body>
${headerHtml}
    <main><div class="content-wrap"><div class="home">
${sectionsHtml}
    </div></div></main>
${footerHtml}
    <script src="${BACKEND}/static/themes/default/theme.js" defer></` + `script>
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
  return `<section class="home-hero${sec.bg_image ? ' home-hero--bg' : ''}">
    ${sec.bg_image ? `<img src="${BACKEND}/media/${esc(sec.bg_image)}" alt="" class="home-hero-bg-img">` : ''}
    <div class="home-hero-inner">
        ${sec.title ? '<h1>' + esc(sec.title) + '</h1>' : ''}
        ${sec.subtitle ? '<p class="home-hero-subtitle">' + esc(sec.subtitle) + '</p>' : ''}
        ${sec.cta_text && sec.cta_url ? '<a href="' + esc(sec.cta_url) + '" class="home-hero-cta">' + esc(sec.cta_text) + '</a>' : ''}
    </div>
</section>`
}

function renderRecentPosts(sec: Section): string {
  const count = Number(sec.count) || 6
  const spaceFilter = sec.space as string | undefined
  let posts = postsData.value
  if (spaceFilter) posts = posts.filter(p => p.space === spaceFilter)
  posts = posts.slice(0, count)

  if (posts.length === 0) return '<section class="home-recent-posts"><h2>Recent Posts</h2><p style="color:#888;padding:1rem 0;">No posts yet.</p></section>'

  const cards = posts.map(p => `
        <article class="post-card">
            ${p.cover ? `<div class="post-card-cover"><img src="${BACKEND}/media/${esc(p.cover)}" alt="" loading="lazy"></div>` : ''}
            <div class="post-card-body">
                <h3><a href="#">${esc(p.title)}</a></h3>
                <div class="post-card-meta">
                    <time>${esc(p.date)}</time>
                    <span class="post-card-space">${esc(p.space)}</span>
                </div>
                ${p.summary ? '<p>' + esc(p.summary) + '</p>' : ''}
            </div>
        </article>`).join('\n')

  return `<section class="home-recent-posts">
    <h2>Recent Posts</h2>
    <div class="post-cards">${cards}
    </div>
</section>`
}

function renderFeaturedPosts(sec: Section): string {
  const slugs = Array.isArray(sec.slugs) ? sec.slugs as string[] : []
  const posts = slugs.map(slug => postsData.value.find(p => `${p.space}/${p.category}/${p.slug}` === slug)).filter(Boolean)

  if (posts.length === 0) return '<section class="home-featured-posts"><p style="color:#888;padding:1rem 0;">No featured posts selected.</p></section>'

  const cards = posts.map(p => `
        <article class="post-card">
            ${p!.cover ? `<div class="post-card-cover"><img src="${BACKEND}/media/${esc(p!.cover)}" alt="" loading="lazy"></div>` : ''}
            <div class="post-card-body">
                <h3><a href="#">${esc(p!.title)}</a></h3>
                <div class="post-card-meta">
                    <time>${esc(p!.date)}</time>
                    <span class="post-card-space">${esc(p!.space)}</span>
                </div>
            </div>
        </article>`).join('\n')

  return `<section class="home-featured-posts">
    ${sec.title ? '<h2>' + esc(sec.title) + '</h2>' : ''}
    <div class="post-cards">${cards}
    </div>
</section>`
}

function renderSpaces(sec: Section): string {
  if (spacesData.value.length === 0) return '<section class="home-spaces"><p style="color:#888;padding:1rem 0;">No spaces yet.</p></section>'

  const cards = spacesData.value.map(s => `
        <a href="#" class="space-card" data-type="${esc(s.space_type)}">
            <div class="space-card-header"><h2>${esc(s.name)}</h2></div>
            ${s.description ? '<p class="space-card-desc">' + esc(s.description) + '</p>' : ''}
            <div class="space-card-footer">
                <span class="space-card-type">${esc(s.space_type)}</span>
            </div>
        </a>`).join('\n')

  return `<section class="home-spaces">
    <div class="space-grid">${cards}
    </div>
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
          <h1>Home Page</h1>
          <p class="sections-subtitle">Editing homepage for the default theme.</p>
        </div>
        <div class="sections-actions">
          <span v-if="saveStatus === 'saved'" class="text-xs text-emerald-600">Saved</span>
          <button
            class="preview-btn"
            :disabled="previewLoading"
            @click="renderServerPreview"
            title="Render via server (Tera templates)"
          >
            {{ previewLoading ? 'Rendering...' : 'Server' }}
          </button>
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
        <!-- Page toggles -->
        <div class="page-toggles">
          <label class="toggle-row">
            <input type="checkbox" v-model="showHeader">
            <span>Show header</span>
          </label>
          <label class="toggle-row">
            <input type="checkbox" v-model="showFooter">
            <span>Show footer</span>
          </label>
        </div>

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

            <!-- Section-specific fields -->
            <div v-if="fieldsFor(sec.type as string).length > 0" class="section-fields">
              <div
                v-for="field in fieldsFor(sec.type as string)"
                :key="field.name"
                class="section-field"
              >
                <label>{{ field.label }}</label>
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
                <template v-else-if="field.field_type === 'slugs'">
                  <textarea
                    :value="slugsText(sec)"
                    @input="updateSlugs(i, ($event.target as HTMLTextAreaElement).value)"
                    rows="3"
                    placeholder="space/category/post (one per line)"
                  ></textarea>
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
    </div>

    <!-- Live preview panel -->
    <div class="preview-panel">
      <div class="preview-toolbar">
        <span class="preview-label">Live Preview</span>
        <div class="preview-actions">
          <button class="preview-action" @click="renderClientPreview" title="Refresh client preview">
            <div class="i-carbon-renew text-sm"></div>
          </button>
          <button class="preview-action" @click="openPreviewTab" title="Open live site in new tab">
            <div class="i-carbon-launch text-sm"></div>
          </button>
        </div>
      </div>
      <div v-if="previewLoading" class="preview-loading">Rendering server preview...</div>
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

.preview-btn {
  font-size: 0.72rem;
  font-weight: 500;
  padding: 0.3rem 0.6rem;
  border-radius: 0.375rem;
  border: 1px solid #c7d2fe;
  background: #fff;
  color: #6366f1;
  cursor: pointer;
  transition: all 0.15s;
}
.preview-btn:hover { background: #eef2ff; border-color: #a5b4fc; }
.preview-btn:disabled { opacity: 0.5; cursor: default; }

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

/* ── Page toggles ──────────────────────────────────────────────── */
.page-toggles {
  display: flex;
  gap: 1rem;
  margin-bottom: 0.75rem;
  padding: 0.5rem 0.6rem;
  background: #fff;
  border: 1px solid #e5e7eb;
  border-radius: 0.5rem;
}
.toggle-row {
  display: flex;
  align-items: center;
  gap: 0.35rem;
  font-size: 0.72rem;
  color: #4b5563;
  cursor: pointer;
  user-select: none;
}
.toggle-row input { accent-color: #6366f1; }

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
