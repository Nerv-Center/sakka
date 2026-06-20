<script setup lang="ts">
/**
 * SectionsEditor — the scope-aware section-editing core shared by both portal
 * editors (the instance home portal and the per-space portal). It owns the
 * section-list CRUD, the per-section themed live preview, and the preview
 * pipeline; it does NOT fetch or persist — the shells own those and pass the
 * sections via v-model (controlled).
 *
 * The RENDER is shared: hero sections go through `renderHeroPreview`, the rest
 * reuse the per-type markup lifted from the two source editors. Only the item
 * SOURCING is scope-branched:
 *   - space (`scope != null`): one shared post pool drained section-by-section
 *     by `demand(sec)` (mirrors the engine's section_post_demand);
 *   - home (`scope == null`): per-section sourcing from `posts`/`spaces` by the
 *     section's own fields (source / space / count / slugs).
 *
 * Page chrome (header/footer) is passed as `previewHeader`/`previewFooter`
 * props rather than hardcoded: the home passes its instance chrome HTML, the
 * space passes nothing and the space-header auto-renders as before.
 *
 * Row edits mutate known fields only and never rebuild section objects, so
 * props this editor has no controls for (full_bleed, background_image,
 * background_color on the section wrapper) survive a round-trip.
 */
import { ref, computed, watch, onMounted, defineComponent, h } from 'vue'
import type { SpaceInfo, SpaceSection, SpaceSectionTypeDef, PostEntry } from '@/api/types'
import { renderHeroPreview, escHtml, type HeroPreviewItem } from '@/kanri/portal/renderHeroPreview'
import FieldRenderer from '@/components/FieldRenderer.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import PresetPicker from '@/components/ui/PresetPicker.vue'

interface FieldDef { name: string; label: string; field_type: string; default?: unknown; options?: string[] }
interface PresetOption { value: string; label: string }

const props = withDefaults(defineProps<{
  /** null = instance/home; a SpaceInfo = that space's portal. */
  scope: SpaceInfo | null
  /** v-model the section list (controlled — the shell owns persistence). */
  modelValue: SpaceSection[]
  sectionTypes: SpaceSectionTypeDef[]
  /** Instance wrapper fields appended to every section (home only). */
  layoutFields?: FieldDef[]
  /** Posts for the preview feed (space pool, or home recent/featured source). */
  posts?: PostEntry[]
  /** Spaces source (home `spaces`/`hero` sections). */
  spaces?: SpaceInfo[]
  /** hero_style key -> resolved mode ("carousel" | "focus"). */
  heroModes?: Record<string, string>
  theme: string
  /** Focus side-head label: the space name or the site title. */
  brand: string
  /** Instance chrome HTML wrapped around the sections (home only). */
  previewHeader?: string
  previewFooter?: string
  /** Preset-picker options (omit, with `expandPreset`, = no picker). */
  presets?: PresetOption[]
  /** Scope-specific preset expansion; the shell provides it (space → its
   *  expandPreset, home → omit). Keeps preset logic out of this component. */
  expandPreset?: (slug: string) => SpaceSection[]
}>(), {
  layoutFields: () => [],
  posts: () => [],
  spaces: () => [],
  heroModes: () => ({}),
  previewHeader: '',
  previewFooter: '',
})

const emit = defineEmits<{ (e: 'update:modelValue', v: SpaceSection[]): void }>()

// Cache-bust the preview's theme assets per editor session: a theme edited
// elsewhere must reflect new styles, not a stale cached copy — but stable
// within the session so the (large) stylesheet is fetched once.
const previewVersion = Date.now()

// ── Controlled mutation ──────────────────────────────────────────────
/** Every edit produces a fresh array and emits it; the shell holds the truth. */
function commit(next: SpaceSection[]) {
  emit('update:modelValue', next)
}

function typeDef(name: string): SpaceSectionTypeDef | undefined {
  return props.sectionTypes.find(t => t.name === name)
}

// ── Section list editing (CRUD) ──────────────────────────────────────
function addSection(typeName: string) {
  const sec: SpaceSection = { type: typeName }
  const fields = [...(typeDef(typeName)?.fields ?? []), ...props.layoutFields]
  for (const f of fields) {
    if (f.default !== undefined) sec[f.name] = JSON.parse(JSON.stringify(f.default))
  }
  commit([...props.modelValue, sec])
}

function removeSection(i: number) {
  const next = props.modelValue.slice()
  next.splice(i, 1)
  commit(next)
}

function move(i: number, dir: -1 | 1) {
  const j = i + dir
  if (j < 0 || j >= props.modelValue.length) return
  const next = props.modelValue.slice()
  ;[next[i], next[j]] = [next[j]!, next[i]!]
  commit(next)
}

function setNumberField(i: number, field: string, raw: string) {
  const sec = props.modelValue[i]
  if (!sec) return
  const updated = { ...sec }
  if (raw === '') {
    // Absent = engine default ("all remaining" for limit).
    delete updated[field]
  } else {
    const n = Number(raw)
    if (Number.isFinite(n)) updated[field] = n
    else return
  }
  const next = props.modelValue.slice()
  next[i] = updated
  commit(next)
}

function setStringField(i: number, field: string, value: string) {
  const sec = props.modelValue[i]
  if (!sec) return
  const next = props.modelValue.slice()
  next[i] = { ...sec, [field]: value }
  commit(next)
}

function setBoolField(i: number, field: string, value: boolean) {
  const sec = props.modelValue[i]
  if (!sec) return
  const next = props.modelValue.slice()
  next[i] = { ...sec, [field]: value }
  commit(next)
}

function setSlugsField(i: number, raw: string) {
  const sec = props.modelValue[i]
  if (!sec) return
  const slugs = raw.split('\n').map(s => s.trim()).filter(Boolean)
  const next = props.modelValue.slice()
  next[i] = { ...sec, slugs }
  commit(next)
}

/** Route a FieldRenderer `@update` (raw value) to the right setter, doing the
 *  numeric / slug coercion here — FieldRenderer emits the raw string. */
function onFieldUpdate(i: number, f: FieldDef, value: string | number | boolean) {
  switch (f.field_type) {
    case 'number':
      setNumberField(i, f.name, String(value))
      break
    case 'boolean':
      setBoolField(i, f.name, Boolean(value))
      break
    case 'slugs':
      setSlugsField(i, String(value))
      break
    default:
      setStringField(i, f.name, String(value))
  }
}

// ── Preset picker (optional) ─────────────────────────────────────────
// PresetPicker needs a `diagram` Component per option; the shells pass
// label/value pairs (not wireframe diagrams), so render a neutral placeholder.
const WfNoop = defineComponent({ render: () => h('div', { class: 'wf-block' }) })
const hasPicker = computed(() => !!props.presets?.length && !!props.expandPreset)
const presetWires = computed(() =>
  (props.presets ?? []).map(p => ({ slug: p.value, name: p.label, diagram: WfNoop })),
)
const presetPick = ref('')
watch(presetPick, slug => {
  if (!slug || !props.expandPreset) return
  commit(props.expandPreset(slug))
  presetPick.value = ''
})

// ── Preview ──────────────────────────────────────────────────────────
const previewRef = ref<HTMLIFrameElement | null>(null)

let previewTimer: ReturnType<typeof setTimeout> | undefined
watch(() => props.modelValue, () => {
  clearTimeout(previewTimer)
  previewTimer = setTimeout(() => renderPreview(), 200)
}, { deep: true })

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

/** A space post → a hero preview item. */
function postItem(p: PostEntry): HeroPreviewItem {
  return {
    title: p.title,
    summary: p.summary || undefined,
    cover: p.cover ? '/media/' + p.cover : undefined,
    date: p.date || undefined,
  }
}

// ── Home per-section sourcing (mirrors HomeSectionsPage) ──────────────
function homeHeroItems(sec: SpaceSection): HeroPreviewItem[] {
  const source = (sec.source as string) || 'spaces'
  const limit = Number(sec.limit) || 5
  if (source === 'spaces') {
    return (props.spaces ?? []).slice(0, limit).map(s => ({
      title: s.name,
      summary: s.description || undefined,
      cover: s.cover ? '/media/' + s.cover : undefined,
      kicker: s.space_type,
      link: '#',
      date: '',
    }))
  }
  return (props.posts ?? []).slice(0, limit).map(p => ({
    title: p.title,
    summary: p.summary || undefined,
    cover: p.cover ? '/media/' + p.cover : undefined,
    kicker: p.tags?.[0] || '',
    link: '#',
    date: p.date || '',
  }))
}

// ── Shared per-type renderers ────────────────────────────────────────
function renderMasthead(): string {
  const name = props.scope?.name ?? props.brand
  const desc = props.scope?.description
  return `<div class="broadsheet-masthead sakka-masthead"><h1>${escHtml(name)}</h1>
      ${desc ? `<p class="dateline">${escHtml(desc)}</p>` : ''}</div>`
}

function renderPostsSection(sec: SpaceSection, items: PostEntry[]): string {
  // A `posts` section names its style directly; a legacy `post_<arr>` maps to <arr>.
  const t = typeof sec.type === 'string' ? sec.type : ''
  const style = (typeof sec.section_style === 'string' && sec.section_style)
    ? sec.section_style
    : (t.startsWith('post_') ? t.slice(5) : 'grid')
  const inner = items.map(p => `<a href="#" class="section-item">
      <span class="item-body" data-source="cover">${p.cover ? `<img class="item-media" src="/media/${escHtml(p.cover)}" alt="" loading="lazy">` : ''}</span>
      <span class="item-title" data-source="title">${escHtml(p.title)}</span>
      ${p.summary ? `<span class="item-desc" data-source="summary">${escHtml(p.summary)}</span>` : ''}
      <span class="item-meta" data-source="date">${escHtml(p.date)}</span>
    </a>`).join('')
  return `<div class="section section--${escHtml(style)}" data-sakka-stagger="fade-up">${inner}</div>`
}

// ── Home collection renderers (mirrors HomeSectionsPage) ──────────────
function postCard(p: PostEntry): string {
  return `<a href="#" class="post-card">
    ${p.cover ? `<img class="post-card-cover" src="/media/${escHtml(p.cover)}" alt="" loading="lazy">` : ''}
    <div class="post-card-body">
        <h3>${escHtml(p.title)}</h3>
        ${p.summary ? '<p>' + escHtml(p.summary) + '</p>' : ''}
        <div class="post-card-meta"><time>${escHtml(p.date)}</time></div>
    </div></a>`
}

function renderPostsLayout(posts: PostEntry[], layout: string): string {
  if (posts.length === 0) return '<p style="color:#888;padding:1rem 0;">No posts yet.</p>'
  const first = posts[0]!
  switch (layout) {
    case 'list':
      return `<div class="post-list">${posts.map(p => `
        <a href="#" class="post-list-item">
            <span class="post-list-date">${escHtml(p.date)}</span>
            <div class="post-list-content"><h3>${escHtml(p.title)}</h3>
                ${p.summary ? '<p>' + escHtml(p.summary) + '</p>' : ''}</div>
            ${p.tags?.length ? '<span class="post-list-badge">' + escHtml(p.tags[0]) + '</span>' : ''}
        </a>`).join('\n')}</div>`
    case 'masonry':
      return `<div class="masonry">${posts.map(p => p.cover
        ? `<a href="#" class="masonry-card">
            <img src="/media/${escHtml(p.cover)}" alt="" loading="lazy">
            <div class="masonry-overlay"><h3>${escHtml(p.title)}</h3></div>
        </a>`
        : `<a href="#" class="masonry-card" style="background:var(--accent);display:flex;align-items:center;justify-content:center;padding:1.5rem;min-height:8rem;">
            <h3 style="color:#fff;margin:0;text-align:center;font-size:1rem;">${escHtml(p.title)}</h3>
        </a>`).join('\n')}</div>`
    case 'magazine': {
      const sidebar = posts.slice(1, 4)
      const rest = posts.slice(4)
      return `<div class="mag-hero">${postCard(first)}
        ${sidebar.length ? `<div class="mag-sidebar-stack">${sidebar.map(p => `<a href="#" class="mag-sidebar-card">
            ${p.cover ? `<img src="/media/${escHtml(p.cover)}" alt="" loading="lazy">` : ''}
            <div class="post-card-body"><h3>${escHtml(p.title)}</h3></div></a>`).join('\n')}</div>` : ''}
      </div>${rest.length ? `<div class="post-cards">${rest.map(postCard).join('\n')}</div>` : ''}`
    }
    case 'broadsheet': {
      const side = posts.slice(1, 5)
      const more = posts.slice(5)
      return `<div class="broadsheet-lead">
        <a href="#" class="broadsheet-lead-article">
            ${first.cover ? `<img src="/media/${escHtml(first.cover)}" alt="" loading="lazy">` : ''}
            <h2>${escHtml(first.title)}</h2>
            ${first.summary ? '<p>' + escHtml(first.summary) + '</p>' : ''}</a>
        ${side.length ? `<div><p class="broadsheet-section-label">Latest</p>
            <ul class="broadsheet-sidebar-list">${side.map(p => `<li><a href="#"><h4>${escHtml(p.title)}</h4>
                <span class="bs-meta">${escHtml(p.date)}</span></a></li>`).join('\n')}</ul></div>` : ''}
      </div>${more.length ? `<p class="broadsheet-section-label">More Stories</p>
        <div class="broadsheet-columns">${more.map(p => `<a href="#" class="broadsheet-col-article">
            ${p.cover ? `<img src="/media/${escHtml(p.cover)}" alt="" loading="lazy">` : ''}
            <h4>${escHtml(p.title)}</h4></a>`).join('\n')}</div>` : ''}`
    }
    default:
      return `<div class="post-cards">${posts.map(postCard).join('\n')}</div>`
  }
}

function renderRecentPosts(sec: SpaceSection): string {
  const count = Number(sec.count) || 6
  const layout = (sec.layout as string) || 'cards'
  const spaceFilter = sec.space as string | undefined
  let posts = props.posts ?? []
  if (spaceFilter) posts = posts.filter(p => p.space === spaceFilter)
  posts = posts.slice(0, count)
  return `<section class="home-recent-posts">
    <h2>Recent Posts</h2>
    ${renderPostsLayout(posts, layout)}
</section>`
}

function renderFeaturedPosts(sec: SpaceSection): string {
  const layout = (sec.layout as string) || 'cards'
  const slugs = Array.isArray(sec.slugs) ? sec.slugs as string[] : []
  const posts = slugs
    .map(slug => (props.posts ?? []).find(p => `${p.space}/${p.category}/${p.slug}` === slug))
    .filter(Boolean) as PostEntry[]
  return `<section class="home-featured-posts">
    ${sec.title ? '<h2>' + escHtml(sec.title) + '</h2>' : ''}
    ${renderPostsLayout(posts, layout)}
</section>`
}

function renderSpaces(sec: SpaceSection): string {
  const count = Number(sec.count) || 6
  const spaces = (props.spaces ?? []).slice(0, count)
  if (spaces.length === 0) return '<section class="home-spaces"><p style="color:#888;padding:1rem 0;">No spaces yet.</p></section>'
  const layout = (sec.layout as string) || 'cards'
  // Map spaces to post-like objects for layout reuse.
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

function renderText(sec: SpaceSection): string {
  return `<section class="home-text">
    ${sec.title ? '<h2>' + escHtml(sec.title) + '</h2>' : ''}
    ${sec.body ? '<div>' + sec.body + '</div>' : ''}
</section>`
}

// ── Render dispatch (shared) ─────────────────────────────────────────
/** Render one section. `pool` is the space's shared post pool (drained here by
 *  demand); for the home it is ignored — home sources per-section from props. */
function renderSection(sec: SpaceSection, pool: PostEntry[]): string {
  if (props.scope) {
    // Space: drain the shared pool by this section's demand, then render.
    const d = demand(sec)
    const take = d === null ? pool.splice(0, pool.length) : pool.splice(0, d)
    if (sec.type === 'masthead') return renderMasthead()
    if (sec.type === 'hero') {
      const mode = props.heroModes?.[sec.hero_style as string] === 'carousel' ? 'carousel' : 'focus'
      return renderHeroPreview(sec, take.map(postItem), mode, props.brand)
    }
    return renderPostsSection(sec, take)
  }
  // Home: source per section type from props.
  switch (sec.type) {
    case 'hero': {
      const mode = props.heroModes?.[sec.hero_style as string] === 'carousel' ? 'carousel' : 'focus'
      return renderHeroPreview(sec, homeHeroItems(sec), mode, props.brand)
    }
    case 'recent_posts': return renderRecentPosts(sec)
    case 'spaces': return renderSpaces(sec)
    case 'featured_posts': return renderFeaturedPosts(sec)
    case 'text': return renderText(sec)
    default: return `<div style="padding:20px;color:#999;">Unknown section: ${escHtml(sec.type)}</div>`
  }
}

function buildPreviewHtml(): string {
  const pool = [...(props.posts ?? [])]
  const hasMasthead = props.modelValue.some(s => s.type === 'masthead')
  // Each section in a section-wrap honoring the wrapper props.
  const body = props.modelValue.map(sec => {
    const styles: string[] = []
    if (typeof sec.background_image === 'string' && sec.background_image)
      styles.push(`background-image:url('/media/${escHtml(sec.background_image)}');background-size:cover;background-position:center;`)
    if (typeof sec.background_color === 'string' && sec.background_color)
      styles.push(`background-color:${escHtml(sec.background_color)};`)
    return `<div class="section-wrap${sec.full_bleed ? ' section-full-bleed' : ''}"${styles.length ? ` style="${styles.join('')}"` : ''}>
      ${renderSection(sec, pool)}</div>`
  }).join('\n')

  const title = props.scope?.name ?? props.brand
  const scopeAttr = props.scope ? `space.${escHtml(props.scope.slug)}` : 'home'
  // Space auto-renders its space-header when no masthead and no instance chrome;
  // the home passes its chrome via previewHeader instead.
  const autoHeader = (props.scope && !hasMasthead && !props.previewHeader)
    ? `<div class="space-header"><h1>${escHtml(props.scope.name)}</h1>
      ${props.scope.description ? `<p class="space-header-desc">${escHtml(props.scope.description)}</p>` : ''}</div>`
    : ''
  const wrapClass = props.scope ? 'space-index' : 'home'

  // Relative asset URLs on purpose: the document is served same-origin by
  // /api/preview/html/{token}; absolute backend origins violate its CSP.
  return `<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>${escHtml(title)} preview</title>
  <link rel="stylesheet" href="/static/themes/${props.theme}/style.css?v=${previewVersion}">
  <script>(()=>{var a=document.documentElement;var b=localStorage.getItem('theme');b&&a.setAttribute('data-theme',b)})()</` + `script>
</head>
<body data-scope="${scopeAttr}" data-density="comfy">
  <div class="page-bg sakka-page" aria-hidden="true"></div>
  ${props.previewHeader ?? ''}
  <main><div class="content-wrap sakka-content"><div class="${wrapClass}">
    ${autoHeader}
    ${body}
  </div></div></main>
  ${props.previewFooter ?? ''}
  <script src="/static/themes/${props.theme}/theme.js?v=${previewVersion}" defer></` + `script>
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

onMounted(() => {
  // First paint once the iframe is mounted.
  setTimeout(() => renderPreview(), 0)
})
</script>

<template>
  <div class="sections-editor">
    <div class="editor-col">
      <div class="sections" data-testid="portal-sections">
        <div
          v-for="(sec, i) in modelValue"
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
              <button class="icon-btn" :disabled="i === modelValue.length - 1" title="Move down" @click="move(i, 1)">
                <span class="i-carbon-chevron-down"></span>
              </button>
              <button class="icon-btn danger" title="Remove" @click="removeSection(i)">
                <span class="i-carbon-trash-can"></span>
              </button>
            </span>
          </div>
          <div v-if="typeDef(sec.type)?.fields.length || layoutFields.length" class="row-fields">
            <template v-for="f in [...(typeDef(sec.type)?.fields ?? []), ...layoutFields]" :key="f.name">
              <!-- bg_color is hidden (moving to Style editor, mirrors HomeSectionsPage). -->
              <template v-if="f.name === 'bg_color'"><!-- hidden --></template>
              <div
                v-else
                v-show="f.name !== 'sticky_height' || !!sec['sticky']"
                class="field"
                :class="{ 'field-style': f.field_type === 'section_style' || f.field_type === 'hero_style' || f.field_type === 'hero_decorator' || f.field_type === 'card_style' }"
              >
                <span v-if="f.field_type !== 'boolean'" class="field-label">{{ f.label }}</span>
                <FieldRenderer
                  :field="f"
                  :value="sec[f.name]"
                  :theme="theme"
                  @update="onFieldUpdate(i, f, $event)"
                />
                <span v-if="f.field_type === 'boolean'" class="field-label">{{ f.label }}</span>
              </div>
            </template>
          </div>
        </div>
        <EmptyState v-if="modelValue.length === 0" compact icon="i-carbon-row-insert">
          <p>No sections — the page will render an empty index. Add one below.</p>
        </EmptyState>
      </div>

      <div class="add-row">
        <span class="add-label">Add section:</span>
        <button
          v-for="t in sectionTypes"
          :key="t.name"
          class="add-chip"
          :data-testid="`portal-add-${t.name}`"
          @click="addSection(t.name)"
        >+ {{ t.label }}</button>
      </div>

      <div v-if="hasPicker" class="preset-row">
        <span class="add-label">Start from preset</span>
        <p class="muted preset-hint">Replaces the section list; customize after.</p>
        <PresetPicker v-model="presetPick" :presets="presetWires" />
      </div>
    </div>

    <div class="preview-col">
      <div class="preview-bar">
        <span>Preview</span>
        <span class="preview-theme">{{ theme }}</span>
      </div>
      <iframe ref="previewRef" class="preview-frame" title="Landing page preview"></iframe>
    </div>
  </div>
</template>

<style scoped>
.sections-editor {
  display: grid;
  grid-template-columns: minmax(330px, 420px) 1fr;
  gap: 0;
  height: 100%;
  min-height: 0;
}

.editor-col {
  padding: 22px 22px 28px 28px;
  overflow-y: auto;
  border-right: 1px solid var(--admin-border);
  min-height: 0;
}
.muted { color: var(--admin-muted); font-size: 13px; }

.sections { display: flex; flex-direction: column; gap: 8px; }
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
.field :deep(.field-input) {
  width: 64px; padding: 3px 6px; font-size: 12px; text-align: right;
  border: 1px solid var(--admin-border); border-radius: 5px;
  background: var(--admin-bg); color: var(--admin-fg); outline: none;
}
.field :deep(.field-input):focus { border-color: var(--admin-accent); }
.field :deep(select.field-input) { width: auto; text-align: left; }
.field :deep(textarea) {
  width: 100%; padding: 4px 6px; font-size: 12px; font-family: inherit;
  border: 1px solid var(--admin-border); border-radius: 5px;
  background: var(--admin-bg); color: var(--admin-fg); outline: none; box-sizing: border-box;
}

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
