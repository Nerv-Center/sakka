<script setup lang="ts">
/**
 * Space Portal — the scope-aware landing-page editor. Edits THIS space's
 * `sections` (the blocks its public index page renders) with a live themed
 * preview, the same way the instance Portal edits the homepage.
 *
 * Data model: the editor always shows the EFFECTIVE sections — explicit
 * `sections` when set, else the expansion of the `layout` preset (a client
 * mirror of the engine's resolve_sections). Saving writes the explicit list
 * and clears `layout`, leaving one source of truth. Presets become
 * quick-starts that prefill the list.
 *
 * Only blog-type spaces get the editor: wiki/notes landings render the
 * theme's dedicated wiki/notes index templates, which ignore sections — a
 * sections editor there would be a dead control.
 *
 * Row edits mutate known fields only and never rebuild section objects, so
 * props this editor has no controls for (full_bleed, background_image,
 * background_color on the section wrapper) survive a round-trip.
 */
import { ref, computed, watch, onMounted } from 'vue'
import {
  getSpace, getSpaceSectionTypes, listSpacePosts, updateSpaceSettings, getSettings,
} from '@/api/client'
import type { SpaceInfo, SpaceSection, SpaceSectionTypeDef, SpaceWithSections, PostEntry } from '@/api/types'
import { useSaveState } from '@/composables/useSaveState'
import { usePageLoad } from '@/composables/usePageLoad'
import EmptyState from '@/components/ui/EmptyState.vue'
import PresetPicker from '@/components/ui/PresetPicker.vue'
import { blogLayoutPresets } from '@/components/ui/wireframes'

const props = defineProps<{ scope: SpaceInfo }>()

const isBlog = computed(() => props.scope.space_type === 'blog')

// ── State ────────────────────────────────────────────────────────────
const sections = ref<SpaceSection[]>([])
const original = ref('')
const catalog = ref<SpaceSectionTypeDef[]>([])
const posts = ref<PostEntry[]>([])
const themeSlug = ref('vanilla-base')
const { saving, saveStatus, error: saveError, save: doSave } = useSaveState()

const isDirty = computed(() => JSON.stringify(sections.value) !== original.value)

/** Client mirror of the engine's expand_preset (content/space.rs). */
function expandPreset(name: string | null | undefined): SpaceSection[] {
  switch (name) {
    case 'magazine':
      return [{ type: 'post_hero', sidebar_count: 3 }, { type: 'post_grid' }]
    case 'masonry':
      return [{ type: 'post_masonry', columns: 3 }]
    case 'list':
      return [{ type: 'post_list' }]
    case 'broadsheet':
      return [
        { type: 'masthead' },
        { type: 'post_lead', sidebar_count: 4 },
        { type: 'post_columns', columns: 3 },
      ]
    default:
      return [{ type: 'post_grid' }]
  }
}

function applySpace(space: SpaceWithSections) {
  // Effective sections: what resolve_sections renders for this space today.
  sections.value = space.sections?.length
    ? JSON.parse(JSON.stringify(space.sections))
    : expandPreset(space.layout)
  original.value = JSON.stringify(sections.value)
}

const loadError = ref('')
const { loading } = usePageLoad(async () => {
  if (!isBlog.value) return
  const [space, types, spacePosts] = await Promise.all([
    getSpace(props.scope.slug) as Promise<SpaceWithSections>,
    getSpaceSectionTypes(),
    listSpacePosts(props.scope.slug).catch(() => [] as PostEntry[]),
  ])
  applySpace(space)
  catalog.value = types
  posts.value = spacePosts
    .filter(p => !p.draft)
    .sort((a, b) => (b.date || '').localeCompare(a.date || ''))
  // The preview renders with the space's effective theme.
  try {
    themeSlug.value = props.scope.theme
      ?? ((await getSettings()).config.default_theme ?? 'vanilla-base')
  } catch { /* keep vanilla-base */ }
}, loadError)

// ── Section list editing ─────────────────────────────────────────────
function typeDef(name: string): SpaceSectionTypeDef | undefined {
  return catalog.value.find(t => t.name === name)
}

function addSection(typeName: string) {
  const sec: SpaceSection = { type: typeName }
  for (const f of typeDef(typeName)?.fields ?? []) {
    if (f.default !== undefined) sec[f.name] = f.default
  }
  sections.value.push(sec)
}

function removeSection(i: number) {
  sections.value.splice(i, 1)
}

function move(i: number, dir: -1 | 1) {
  const j = i + dir
  if (j < 0 || j >= sections.value.length) return
  const arr = sections.value
  ;[arr[i], arr[j]] = [arr[j]!, arr[i]!]
}

function setNumberField(i: number, field: string, raw: string) {
  const sec = sections.value[i]
  if (!sec) return
  if (raw === '') {
    // Absent = engine default ("all remaining" for limit).
    delete sec[field]
  } else {
    const n = Number(raw)
    if (Number.isFinite(n)) sec[field] = n
  }
  sections.value = [...sections.value]
}

function applyPreset(slug: string) {
  if (!slug) return
  sections.value = expandPreset(slug)
  presetPick.value = ''
}
const presetPick = ref('')
watch(presetPick, applyPreset)

// ── Save ─────────────────────────────────────────────────────────────
function save() {
  doSave(async () => {
    // Explicit sections become the single source of truth; the preset name
    // would otherwise linger as invisible dead state.
    const updated = await updateSpaceSettings(props.scope.slug, {
      sections: sections.value,
      layout: '',
    }) as SpaceWithSections
    applySpace(updated)
  })
}

// ── Preview ──────────────────────────────────────────────────────────
const previewRef = ref<HTMLIFrameElement | null>(null)

let previewTimer: ReturnType<typeof setTimeout> | undefined
watch(sections, () => {
  clearTimeout(previewTimer)
  previewTimer = setTimeout(() => renderPreview(), 200)
}, { deep: true })

function esc(s: unknown): string {
  if (!s) return ''
  return String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')
}

/** Client mirror of section_post_demand: posts each section consumes. */
function demand(sec: SpaceSection): number | null {
  switch (sec.type) {
    case 'masthead': return 0
    case 'post_hero': return 1 + (typeof sec.sidebar_count === 'number' ? sec.sidebar_count : 3)
    case 'post_lead': return 1 + (typeof sec.sidebar_count === 'number' ? sec.sidebar_count : 4)
    default: return typeof sec.limit === 'number' ? sec.limit : null
  }
}

function postCard(p: PostEntry): string {
  return `<a href="#" class="post-card">
    ${p.cover ? `<img class="post-card-cover" src="/media/${esc(p.cover)}" alt="" loading="lazy">` : ''}
    <div class="post-card-body"><h3>${esc(p.title)}</h3>
      ${p.summary ? `<p>${esc(p.summary)}</p>` : ''}
      <div class="post-card-meta"><time>${esc(p.date)}</time></div>
    </div></a>`
}

/** Render one section with the theme's real classes so its CSS styles it. */
function renderSection(sec: SpaceSection, pool: PostEntry[]): string {
  const d = demand(sec)
  const take = d === null ? pool.splice(0, pool.length) : pool.splice(0, d)
  switch (sec.type) {
    case 'masthead':
      return `<div class="broadsheet-masthead sakka-masthead"><h1>${esc(props.scope.name)}</h1>
        ${props.scope.description ? `<p class="dateline">${esc(props.scope.description)}</p>` : ''}</div>`
    case 'post_hero': {
      const [first, ...side] = take
      if (!first) return ''
      return `<div class="mag-hero"><a href="#" class="mag-hero-card">
          ${first.cover ? `<img src="/media/${esc(first.cover)}" alt="" loading="lazy">` : ''}
          <div class="post-card-body"><h3>${esc(first.title)}</h3>
            ${first.summary ? `<p>${esc(first.summary)}</p>` : ''}
            <div class="post-card-meta"><time>${esc(first.date)}</time></div></div></a>
        ${side.length ? `<div class="mag-sidebar-stack">${side.map(p => `<a href="#" class="mag-sidebar-card">
          ${p.cover ? `<img src="/media/${esc(p.cover)}" alt="" loading="lazy">` : ''}
          <div class="post-card-body"><h3>${esc(p.title)}</h3></div></a>`).join('')}</div>` : ''}</div>`
    }
    case 'post_lead': {
      const [first, ...side] = take
      if (!first) return ''
      return `<div class="broadsheet-lead"><a href="#" class="broadsheet-lead-article">
          ${first.cover ? `<img src="/media/${esc(first.cover)}" alt="" loading="lazy">` : ''}
          <h2>${esc(first.title)}</h2>
          ${first.summary ? `<p>${esc(first.summary)}</p>` : ''}</a>
        ${side.length ? `<div><p class="broadsheet-section-label">Latest</p>
          <ul class="broadsheet-latest">${side.map(p => `<li><a href="#">${esc(p.title)}
            <span class="bs-meta">${esc(p.date)}</span></a></li>`).join('')}</ul></div>` : ''}</div>`
    }
    case 'post_masonry':
      return `<div class="masonry">${take.map(p => `<a href="#" class="masonry-card">
        ${p.cover ? `<img src="/media/${esc(p.cover)}" alt="" loading="lazy">` : ''}
        <div class="masonry-overlay"><h3>${esc(p.title)}</h3></div></a>`).join('')}</div>`
    case 'post_list':
      return `<div class="post-list">${take.map(p => `<a href="#" class="post-list-item">
        <span class="post-list-date">${esc(p.date)}</span>
        <div class="post-list-content"><h3>${esc(p.title)}</h3>
          ${p.summary ? `<p>${esc(p.summary)}</p>` : ''}</div></a>`).join('')}</div>`
    case 'post_columns':
      return `${take.length ? '<p class="broadsheet-section-label">More Stories</p>' : ''}
        <div class="broadsheet-columns">${take.map(p => `<a href="#" class="broadsheet-col-article">
          ${p.cover ? `<img src="/media/${esc(p.cover)}" alt="" loading="lazy">` : ''}
          <h4>${esc(p.title)}</h4>
          ${p.summary ? `<p>${esc(p.summary)}</p>` : ''}</a>`).join('')}</div>`
    default:
      return `<div class="post-cards">${take.map(postCard).join('')}</div>`
  }
}

function buildPreviewHtml(): string {
  const pool = [...posts.value]
  const hasMasthead = sections.value.some(s => s.type === 'masthead')
  // Mirror space_index.html: auto space-header when no masthead section,
  // each section in a section-wrap honoring the wrapper props.
  const body = sections.value.map(sec => {
    const styles: string[] = []
    if (typeof sec.background_image === 'string' && sec.background_image)
      styles.push(`background-image:url('/media/${esc(sec.background_image)}');background-size:cover;background-position:center;`)
    if (typeof sec.background_color === 'string' && sec.background_color)
      styles.push(`background-color:${esc(sec.background_color)};`)
    return `<div class="section-wrap${sec.full_bleed ? ' section-full-bleed' : ''}"${styles.length ? ` style="${styles.join('')}"` : ''}>
      ${renderSection(sec, pool)}</div>`
  }).join('\n')

  // Relative asset URLs on purpose: the document is served same-origin by
  // /api/preview/html/{token}; absolute backend origins violate its CSP.
  return `<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>${esc(props.scope.name)} preview</title>
  <link rel="stylesheet" href="/static/themes/${themeSlug.value}/style.css">
  <script>(()=>{var a=document.documentElement;var b=localStorage.getItem('theme');b&&a.setAttribute('data-theme',b)})()</` + `script>
</head>
<body data-scope="space.${esc(props.scope.slug)}" data-density="comfy">
  <div class="page-bg sakka-page" aria-hidden="true"></div>
  <header class="site-header sakka-site-header"><nav class="site-nav">
    <a href="#" class="site-title"><span>${esc(props.scope.name)}</span></a>
  </nav></header>
  <main><div class="content-wrap sakka-content"><div class="space-index">
    ${hasMasthead ? '' : `<div class="space-header"><h1>${esc(props.scope.name)}</h1>
      ${props.scope.description ? `<p class="space-header-desc">${esc(props.scope.description)}</p>` : ''}</div>`}
    ${body}
  </div></div></main>
  <script src="/static/themes/${themeSlug.value}/theme.js" defer></` + `script>
</body>
</html>`
}

async function renderPreview() {
  if (!previewRef.value) return
  const html = buildPreviewHtml()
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

const publicPath = computed(() => `/blogs/${props.scope.slug}/`)

onMounted(() => {
  // First paint after data load (loading flips false → iframe mounts).
  const stop = watch(loading, l => {
    if (!l) { setTimeout(() => renderPreview(), 0); stop() }
  }, { immediate: true })
})
</script>

<template>
  <div v-if="!isBlog" class="portal-punt">
    <div class="crumb">{{ scope.slug }} <span class="sep">/</span> portal</div>
    <h2 class="title">Portal</h2>
    <EmptyState icon="i-carbon-template" data-testid="portal-non-blog">
      <p>
        This {{ scope.space_type }} space's landing page is the theme's
        {{ scope.space_type }} index — it has no composable sections.
      </p>
    </EmptyState>
  </div>

  <div v-else-if="loading" class="portal-punt">
    <p class="muted">Loading portal…</p>
  </div>

  <div v-else class="portal" data-testid="space-portal">
    <div class="editor-col">
      <div class="head">
        <div>
          <div class="crumb">{{ scope.slug }} <span class="sep">/</span> portal</div>
          <h2 class="title">Portal</h2>
          <p class="muted">The landing page readers see at {{ publicPath }}</p>
        </div>
        <div class="head-actions">
          <span v-if="saveStatus === 'saved'" class="save-status">Saved</span>
          <button class="btn-save" :disabled="!isDirty || saving" data-testid="portal-save" @click="save">
            {{ saving ? 'Saving…' : 'Save' }}
          </button>
        </div>
      </div>
      <p v-if="loadError" class="error">{{ loadError }}</p>
      <p v-if="saveError" class="error">{{ saveError }}</p>

      <div class="sections">
        <div
          v-for="(sec, i) in sections"
          :key="i"
          class="section-row"
          data-testid="portal-section-row"
        >
          <div class="row-head">
            <span class="row-label">{{ typeDef(sec.type)?.label ?? sec.type }}</span>
            <span class="row-actions">
              <button class="icon-btn" :disabled="i === 0" title="Move up" @click="move(i, -1)">
                <span class="i-carbon-chevron-up"></span>
              </button>
              <button class="icon-btn" :disabled="i === sections.length - 1" title="Move down" @click="move(i, 1)">
                <span class="i-carbon-chevron-down"></span>
              </button>
              <button class="icon-btn danger" title="Remove" @click="removeSection(i)">
                <span class="i-carbon-trash-can"></span>
              </button>
            </span>
          </div>
          <div v-if="typeDef(sec.type)?.fields.length" class="row-fields">
            <label v-for="f in typeDef(sec.type)!.fields" :key="f.name" class="field">
              <span class="field-label">{{ f.label }}</span>
              <input
                type="number"
                class="field-input"
                :value="typeof sec[f.name] === 'number' ? sec[f.name] : ''"
                :placeholder="f.default !== undefined ? String(f.default) : 'all'"
                min="0"
                @change="setNumberField(i, f.name, ($event.target as HTMLInputElement).value)"
              >
            </label>
          </div>
        </div>
        <EmptyState v-if="sections.length === 0" compact icon="i-carbon-row-insert">
          <p>No sections — the page will render an empty index. Add one below.</p>
        </EmptyState>
      </div>

      <div class="add-row">
        <span class="add-label">Add section:</span>
        <button
          v-for="t in catalog"
          :key="t.name"
          class="add-chip"
          :data-testid="`portal-add-${t.name}`"
          @click="addSection(t.name)"
        >+ {{ t.label }}</button>
      </div>

      <div class="preset-row">
        <span class="add-label">Start from preset</span>
        <p class="muted preset-hint">Replaces the section list; customize after.</p>
        <PresetPicker v-model="presetPick" :presets="blogLayoutPresets" />
      </div>
    </div>

    <div class="preview-col">
      <div class="preview-bar">
        <span>Preview — {{ publicPath }}</span>
        <span class="preview-theme">{{ themeSlug }}</span>
      </div>
      <iframe ref="previewRef" class="preview-frame" title="Landing page preview"></iframe>
    </div>
  </div>
</template>

<style scoped>
.portal {
  display: grid;
  grid-template-columns: minmax(330px, 420px) 1fr;
  gap: 0;
  height: 100%;
  min-height: 0;
}
.portal-punt { padding: 28px; max-width: 720px; }

.editor-col {
  padding: 22px 22px 28px 28px;
  overflow-y: auto;
  border-right: 1px solid var(--admin-border);
  min-height: 0;
}
.head { display: flex; align-items: flex-start; justify-content: space-between; gap: 12px; margin-bottom: 14px; }
.head-actions { display: flex; align-items: center; gap: 8px; }
.crumb {
  font-family: 'JetBrains Mono', ui-monospace, monospace; font-size: 10px;
  letter-spacing: .12em; text-transform: uppercase; color: var(--admin-accent);
}
.crumb .sep { opacity: .4; margin: 0 5px; }
.title { font-size: 22px; font-weight: 600; letter-spacing: -0.01em; margin: 6px 0 4px; color: var(--admin-fg); }
.muted { color: var(--admin-muted); font-size: 13px; }
.error { color: #b91c1c; font-size: 13px; margin: 8px 0; }
.save-status { font-size: 12px; color: var(--admin-muted); }
.btn-save {
  padding: 6px 16px; border-radius: 6px; border: none; cursor: pointer;
  background: var(--admin-accent); color: var(--admin-accent-fg, #fff);
  font-size: 13px; font-weight: 600;
}
.btn-save:disabled { opacity: .45; cursor: default; }

.sections { display: flex; flex-direction: column; gap: 8px; margin-top: 14px; }
.section-row {
  border: 1px solid var(--admin-border); border-radius: 8px;
  padding: 9px 12px; background: var(--admin-surface);
}
.row-head { display: flex; align-items: center; justify-content: space-between; }
.row-label { font-size: 13px; font-weight: 600; color: var(--admin-fg); }
.row-actions { display: flex; gap: 2px; }
.icon-btn {
  width: 24px; height: 24px; display: flex; align-items: center; justify-content: center;
  background: transparent; border: none; border-radius: 5px; cursor: pointer;
  color: var(--admin-muted); font-size: 13px;
}
.icon-btn:hover { background: var(--admin-accent-soft, #eef2ff); color: var(--admin-accent); }
.icon-btn.danger:hover { color: #b91c1c; background: #fef2f2; }
.icon-btn:disabled { opacity: .3; cursor: default; }

.row-fields { display: flex; gap: 12px; margin-top: 8px; }
.field { display: flex; align-items: center; gap: 6px; }
.field-label { font-size: 11px; color: var(--admin-muted); }
.field-input {
  width: 64px; padding: 3px 6px; font-size: 12px; text-align: right;
  border: 1px solid var(--admin-border); border-radius: 5px;
  background: var(--admin-bg); color: var(--admin-fg); outline: none;
}
.field-input:focus { border-color: var(--admin-accent); }

.add-row { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin-top: 14px; }
.add-label { font-size: 11px; font-weight: 600; text-transform: uppercase; letter-spacing: .05em; color: var(--admin-muted); }
.add-chip {
  font-size: 12px; padding: 3px 10px; border-radius: 999px; cursor: pointer;
  border: 1px solid var(--admin-border); background: var(--admin-surface); color: var(--admin-fg);
}
.add-chip:hover { border-color: var(--admin-accent); color: var(--admin-accent); }

.preset-row { margin-top: 18px; padding-top: 14px; border-top: 1px solid var(--admin-border); }
.preset-hint { margin: 2px 0 8px; font-size: 12px; }

.preview-col { display: flex; flex-direction: column; min-height: 0; background: var(--admin-bg); }
.preview-bar {
  display: flex; justify-content: space-between; align-items: center;
  padding: 8px 14px; font-size: 11px; font-weight: 600; letter-spacing: .05em;
  text-transform: uppercase; color: var(--admin-muted);
  border-bottom: 1px solid var(--admin-border);
}
.preview-theme { text-transform: none; letter-spacing: 0; font-weight: 400; }
.preview-frame { flex: 1; width: 100%; border: none; background: #fff; }
</style>
