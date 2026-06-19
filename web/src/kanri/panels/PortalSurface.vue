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
import SectionStyleGallery from '@/components/SectionStyleGallery.vue'
import HeroStyleGallery from '@/components/HeroStyleGallery.vue'
import HeroDecoratorGallery from '@/components/HeroDecoratorGallery.vue'
import { blogLayoutPresets } from '@/components/ui/wireframes'

const props = defineProps<{ scope: SpaceInfo }>()

const isBlog = computed(() => props.scope.space_type === 'blog')

// ── State ────────────────────────────────────────────────────────────
const sections = ref<SpaceSection[]>([])
const original = ref('')
const catalog = ref<SpaceSectionTypeDef[]>([])
const posts = ref<PostEntry[]>([])
const themeSlug = ref('vanilla-base')
// Cache-bust the preview's theme assets per editor session. A theme whose CSS
// was edited elsewhere and is then previewed here must reflect the new styles,
// not a stale browser-cached copy. Stable within the session so the (large)
// stylesheet is fetched once, not re-downloaded on every debounced re-render.
const previewVersion = Date.now()
const { saving, saveStatus, error: saveError, save: doSave } = useSaveState()

const isDirty = computed(() => JSON.stringify(sections.value) !== original.value)

/** Client mirror of the engine's expand_preset (content/space.rs): presets are
 *  `posts` sections keyed by `section_style` (the arrangement). */
function expandPreset(name: string | null | undefined): SpaceSection[] {
  switch (name) {
    case 'magazine':
      return [{ type: 'posts', section_style: 'hero', limit: 4 }, { type: 'posts', section_style: 'grid' }]
    case 'masonry':
      return [{ type: 'posts', section_style: 'masonry' }]
    case 'list':
      return [{ type: 'posts', section_style: 'list' }]
    case 'broadsheet':
      return [
        { type: 'masthead' },
        { type: 'posts', section_style: 'lead', limit: 5 },
        { type: 'posts', section_style: 'columns' },
      ]
    default:
      return [{ type: 'posts', section_style: 'grid' }]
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

function setStringField(i: number, field: string, value: string) {
  const sec = sections.value[i]
  if (!sec) return
  sec[field] = value
  sections.value = [...sections.value]
}

const OPT_LABEL: Record<string, string> = {
  spaces: 'Feature blogs',
  recent: 'Recent posts',
  picked: 'Picked posts',
  transparent: 'Transparent',
  solid: 'Solid',
  behind: 'Behind hero',
  front: 'In front of hero',
}
function optionLabel(v: string): string {
  return OPT_LABEL[v] ?? v
}

function setBoolField(i: number, field: string, value: boolean) {
  const sec = sections.value[i]; if (!sec) return
  sec[field] = value; sections.value = [...sections.value]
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
    case 'hero': return typeof sec.limit === 'number' ? sec.limit : 5
    default: return typeof sec.limit === 'number' ? sec.limit : null
  }
}

/** Render one section through the generic `.section--<style>` structure — the
 *  client mirror of partials/section.html. The arrangement (grid / hero / lead /
 *  …) is pure CSS, so every post-collection section is the same markup keyed by
 *  its section_style; the theme's `.section--<style>` rules lay it out. */
function renderSection(sec: SpaceSection, pool: PostEntry[]): string {
  const d = demand(sec)
  const take = d === null ? pool.splice(0, pool.length) : pool.splice(0, d)
  if (sec.type === 'masthead') {
    return `<div class="broadsheet-masthead sakka-masthead"><h1>${esc(props.scope.name)}</h1>
      ${props.scope.description ? `<p class="dateline">${esc(props.scope.description)}</p>` : ''}</div>`
  }
  if (sec.type === 'hero') {
    const heroStyle = typeof sec.hero_style === 'string' ? sec.hero_style : 'focus'
    const deco = typeof sec.decorator === 'string' ? sec.decorator : ''
    const img = typeof sec.hero_image === 'string' ? sec.hero_image : ''
    const mascotSize = typeof sec.mascot_size === 'string' ? sec.mascot_size : 'lg'
    const mascotLayer = typeof sec.mascot_layer === 'string' ? sec.mascot_layer : 'behind'
    const mascotAnchor = typeof sec.mascot_anchor === 'string' ? sec.mascot_anchor : 'bottom-right'
    const mascotFlip = !!sec.mascot_flip
    // Structural mirror of partials/hero.html: .hero-stage > .hero-deco > .hero--<style>
    const decoClass = deco ? ` hero-deco--${esc(deco)}` : ''
    let inner: string
    if (heroStyle === 'carousel') {
      const slides = take.map(p => `<article class="carousel-slide hero-item">
        <div class="item-media">${p.cover ? `<img class="item-media" src="/media/${esc(p.cover)}" alt="" loading="lazy">` : ''}</div>
        <div class="slide-caption"><h2 class="item-title">${esc(p.title)}</h2></div>
      </article>`).join('')
      inner = `<div class="hero hero--${esc(heroStyle)} sakka-carousel" data-autoplay="true" data-interval="6000">
        <div class="carousel-viewport"><div class="carousel-track">${slides}</div></div>
        <button class="carousel-prev" aria-label="Previous"></button>
        <button class="carousel-next" aria-label="Next"></button>
        <div class="carousel-dots"></div>
      </div>`
    } else {
      const lead = take[0]
      const rest = take.slice(1)
      const leadHtml = lead ? `<article class="focus-lead hero-item" data-hero-lead="true">
        <a class="lead-link" href="#">
          <div class="item-media">${lead.cover ? `<img src="/media/${esc(lead.cover)}" alt="" loading="lazy">` : ''}</div>
          <h2 class="item-title">${esc(lead.title)}</h2>
          ${lead.summary ? `<p class="item-summary">${esc(lead.summary)}</p>` : ''}
          <div class="item-meta">${esc(lead.date)}</div>
        </a>
      </article>` : ''
      const sideItems = rest.map(p => `<li class="np-item">
        <a class="np-row" href="#"><span class="np-title">${esc(p.title)}</span><span class="np-meta">${esc(p.date)}</span></a>
      </li>`).join('')
      const sideHtml = rest.length ? `<aside class="focus-side"><div class="side-head">${esc(props.scope.name)}</div><ul class="np-index">${sideItems}</ul></aside>` : ''
      inner = `<div class="hero hero--${esc(heroStyle)}">${leadHtml}${sideHtml}</div>`
    }
    const mascotHtml = (deco && img)
      ? `<div class="hero-deco-image m-${esc(mascotSize)} m-${esc(mascotLayer)} m-anchor-${esc(mascotAnchor)}${mascotFlip ? ' m-flip' : ''}" aria-hidden="true">
        <img class="mascot-photo" src="/media/${esc(img)}" alt="">
      </div>`
      : ''
    return `<div class="hero-stage"><div class="hero-deco${decoClass}">${inner}</div>${mascotHtml}</div>`
  }
  // A `posts` section names its style directly; a legacy `post_<arr>` maps to <arr>.
  const t = typeof sec.type === 'string' ? sec.type : ''
  const style = (typeof sec.section_style === 'string' && sec.section_style)
    ? sec.section_style
    : (t.startsWith('post_') ? t.slice(5) : 'grid')
  const items = take.map(p => `<a href="#" class="section-item">
      <span class="item-body" data-source="cover">${p.cover ? `<img class="item-media" src="/media/${esc(p.cover)}" alt="" loading="lazy">` : ''}</span>
      <span class="item-title" data-source="title">${esc(p.title)}</span>
      ${p.summary ? `<span class="item-desc" data-source="summary">${esc(p.summary)}</span>` : ''}
      <span class="item-meta" data-source="date">${esc(p.date)}</span>
    </a>`).join('')
  return `<div class="section section--${esc(style)}" data-sakka-stagger="fade-up">${items}</div>`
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
  <link rel="stylesheet" href="/static/themes/${themeSlug.value}/style.css?v=${previewVersion}">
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
  <script src="/static/themes/${themeSlug.value}/theme.js?v=${previewVersion}" defer></` + `script>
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
            <template v-for="f in typeDef(sec.type)!.fields" :key="f.name">
              <div v-if="f.field_type === 'section_style'" class="field field-style">
                <span class="field-label">{{ f.label }}</span>
                <SectionStyleGallery
                  :model-value="typeof sec[f.name] === 'string' ? (sec[f.name] as string) : ((f.default as string) ?? 'grid')"
                  :theme="themeSlug"
                  @update:model-value="setStringField(i, f.name, $event)"
                />
              </div>
              <div v-else-if="f.field_type === 'hero_style'" class="field field-style">
                <span class="field-label">{{ f.label }}</span>
                <HeroStyleGallery
                  :model-value="(sec[f.name] as string) || (f.default as string) || 'focus'"
                  :theme="themeSlug"
                  @update:model-value="setStringField(i, f.name, $event)"
                />
              </div>
              <div v-else-if="f.field_type === 'hero_decorator'" class="field field-style">
                <span class="field-label">{{ f.label }}</span>
                <HeroDecoratorGallery
                  :model-value="(sec[f.name] as string) ?? (f.default as string) ?? ''"
                  :theme="themeSlug"
                  @update:model-value="setStringField(i, f.name, $event)"
                />
              </div>
              <label v-else-if="f.field_type === 'select'" class="field">
                <span class="field-label">{{ f.label }}</span>
                <select
                  class="field-input"
                  :value="(sec[f.name] as string) ?? (f.default as string) ?? ''"
                  @change="setStringField(i, f.name, ($event.target as HTMLSelectElement).value)"
                >
                  <option v-for="opt in f.options || []" :key="opt" :value="opt">{{ optionLabel(opt) }}</option>
                </select>
              </label>
              <label v-else-if="f.field_type === 'image' || f.field_type === 'text'" class="field">
                <span class="field-label">{{ f.label }}</span>
                <input
                  type="text"
                  class="field-input"
                  :value="(sec[f.name] as string) ?? ''"
                  :placeholder="f.field_type === 'image' ? 'media/…' : ''"
                  @change="setStringField(i, f.name, ($event.target as HTMLInputElement).value)"
                >
              </label>
              <label v-else-if="f.field_type === 'boolean'" class="field">
                <span class="field-label">{{ f.label }}</span>
                <input
                  type="checkbox"
                  :checked="!!sec[f.name]"
                  @change="setBoolField(i, f.name, ($event.target as HTMLInputElement).checked)"
                >
              </label>
              <label v-else class="field">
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
            </template>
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

.row-fields { display: flex; flex-wrap: wrap; gap: 12px; margin-top: 8px; }
.field { display: flex; align-items: center; gap: 6px; }
.field-style { flex-basis: 100%; flex-direction: column; align-items: stretch; gap: 5px; }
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
