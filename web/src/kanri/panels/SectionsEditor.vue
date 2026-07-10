<script setup lang="ts">
/**
 * SectionsEditor — the scope-aware section-editing core shared by both portal
 * editors (the instance home portal and the per-space portal). It owns the
 * section-list CRUD, the per-section themed live preview, and the preview
 * pipeline; it does NOT fetch or persist — the shells own those and pass the
 * sections via v-model (controlled).
 *
 * The RENDER is shared: hero sections fetch a server-rendered fragment via the
 * hero-preview endpoint (faithful to the real partial); the rest reuse per-type
 * markup lifted from the two source editors. Only the item SOURCING is scope-branched:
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
import { ref, computed, watch, onMounted } from 'vue'
import { useI18n } from 'vue-i18n'
import type { SpaceInfo, SpaceSection, SpaceSectionTypeDef, PostEntry } from '@/api/types'
import { heroPreview, renderHomePreview } from '@/api/client'
import { escHtml } from '@/kanri/portal/esc'
import { usePreviewFrame, type PreviewDoc } from '@/composables/usePreviewFrame'
import SectionFieldRow from '@/kanri/panels/SectionFieldRow.vue'
import DisclosureSection from '@/components/ui/DisclosureSection.vue'
import EmptyState from '@/components/ui/EmptyState.vue'
import PresetPicker, { type PresetDef } from '@/components/ui/PresetPicker.vue'

interface FieldDef {
  name: string
  label: string
  field_type: string
  default?: unknown
  options?: string[]
  group?: string
  control?: string
  hint?: string
  show_when?: { field: string; eq: unknown }
  collapsible?: boolean
}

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
  /** Admin light/dark mode. The preview renders in this mode (the editor's
   *  working mode); the in-preview theme toggle can still flip it for a look. */
  mode?: 'light' | 'dark'
  /** Focus side-head label: the space name or the site title. */
  brand: string
  /** Instance chrome HTML wrapped around the sections (home only). */
  previewHeader?: string
  previewFooter?: string
  /** Preset-picker options (omit, with `expandPreset`, = no picker). */
  presets?: PresetDef[]
  /** Scope-specific preset expansion; the shell provides it (space → its
   *  expandPreset, home → omit). Keeps preset logic out of this component. */
  expandPreset?: (slug: string) => SpaceSection[]
  /** Home-path chrome data (nav, header, footer). When present AND scope===null,
   *  the preview uses the server path (/home-sections/render) instead of the
   *  client mirror, so card styles etc. match the real visitor view exactly. */
  homeChrome?: {
    nav_links: { label: string; url: string; icon?: string }[]
    header: Record<string, unknown>
    footer: { text: string }
  }
}>(), {
  layoutFields: () => [],
  posts: () => [],
  spaces: () => [],
  heroModes: () => ({}),
  previewHeader: '',
  previewFooter: '',
})

const emit = defineEmits<{ (e: 'update:modelValue', v: SpaceSection[]): void }>()

const { t } = useI18n()

// ── Field grouping ───────────────────────────────────────────────────
/** Partition a section's fields (type fields + shared layout fields) by the
 *  schema's `group`, preserving first-appearance order. Ungrouped fields keep
 *  the flat rendering; a group with any `collapsible` field renders as a
 *  disclosure, closed until one of its fields holds a value. */
type FieldGroup = { name: string | null; fields: FieldDef[]; collapsible: boolean }
function fieldGroups(typeFields: FieldDef[]): FieldGroup[] {
  const out: FieldGroup[] = []
  for (const f of [...typeFields, ...props.layoutFields]) {
    const key = f.group ?? null
    let g = out.find(x => x.name === key)
    if (!g) { g = { name: key, fields: [], collapsible: false }; out.push(g) }
    g.fields.push(f)
    if (f.collapsible) g.collapsible = true
  }
  return out
}
/** Schema-declared conditional visibility: show while `show_when.field` equals
 *  `show_when.eq` (an unset field counts as its default, so e.g. scroll
 *  distance stays hidden until "pin while scrolling" is switched on). */
function fieldVisible(sec: SpaceSection, f: FieldDef): boolean {
  if (f.name === 'bg_color') return false // moving to the Style editor (mirrors HomeSectionsPage)
  if (!f.show_when) return true
  return (sec as Record<string, unknown>)[f.show_when.field] === f.show_when.eq
}
/** Per-section disclosure state; before any interaction a collapsible group is
 *  open only when one of its fields holds a NON-DEFAULT value (adding a section
 *  seeds schema defaults into it, so mere presence would always open it). */
const openGroups = ref<Record<string, boolean>>({})
function fieldIsSet(value: unknown, def: unknown): boolean {
  if (value === undefined || value === null || value === '') return false
  return JSON.stringify(value) !== JSON.stringify(def)
}
function groupOpen(i: number, g: FieldGroup, sec: SpaceSection): boolean {
  const key = `${i}:${g.name}`
  const stored = openGroups.value[key]
  if (stored !== undefined) return stored
  if (!g.collapsible) return true
  const s = sec as Record<string, unknown>
  return g.fields.some(f => fieldIsSet(s[f.name], f.default))
}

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
  pendingImmediate.value = true
  commit([...props.modelValue, sec])
}

function removeSection(i: number) {
  const next = props.modelValue.slice()
  next.splice(i, 1)
  pendingImmediate.value = true
  commit(next)
}

function move(i: number, dir: -1 | 1) {
  const j = i + dir
  if (j < 0 || j >= props.modelValue.length) return
  const next = props.modelValue.slice()
  ;[next[i], next[j]] = [next[j]!, next[i]!]
  pendingImmediate.value = true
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
 *  numeric / slug coercion here — FieldRenderer emits the raw string.
 *  Discrete picker types (card_style, section_style, hero_*, boolean, preset)
 *  set pendingImmediate so the watcher skips the debounce and renders right away. */
function onFieldUpdate(i: number, f: FieldDef, value: string | number | boolean) {
  const discrete = (
    f.field_type === 'section_style' ||
    f.field_type === 'hero_style' ||
    f.field_type === 'hero_decorator' ||
    f.field_type === 'card_style' ||
    f.field_type === 'preset' ||
    f.field_type === 'boolean'
  )
  if (discrete) pendingImmediate.value = true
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
const hasPicker = computed(() => !!props.presets?.length && !!props.expandPreset)
const presetPick = ref('')
watch(presetPick, slug => {
  if (!slug || !props.expandPreset) return
  pendingImmediate.value = true
  commit(props.expandPreset(slug))
  presetPick.value = ''
})

// ── Preview ──────────────────────────────────────────────────────────
const iframeA = ref<HTMLIFrameElement | null>(null)
const iframeB = ref<HTMLIFrameElement | null>(null)
const frame = usePreviewFrame({ a: iframeA, b: iframeB })
// Destructure so the template can auto-unwrap as a top-level ref.
const { frontIs: frameFrontIs } = frame

let previewTimer: ReturnType<typeof setTimeout> | undefined
// Set to true by discrete-pick mutators (card_style, section_style, hero_*,
// boolean, add/remove/move) before they commit(); the watcher reads and clears
// it to decide whether to render immediately or wait for the debounce.
const pendingImmediate = ref(false)
// Re-render whenever ANY input that shapes the preview changes — not just the
// section list. The header/footer chrome, theme, light/dark mode, and feed data
// all feed the rendered document, so each must trigger a fresh (debounced) render.
// Watching only modelValue left chrome/mode edits stale until a section changed.
// homeChrome is also included so chrome edits (nav/branding/footer) trigger re-renders.
watch(
  () => [
    props.modelValue, props.previewHeader, props.previewFooter,
    props.theme, props.mode, props.homeChrome, props.posts, props.spaces, props.heroModes, props.brand,
  ],
  () => {
    clearTimeout(previewTimer)
    if (pendingImmediate.value) {
      pendingImmediate.value = false
      renderPreview()
    } else {
      previewTimer = setTimeout(() => renderPreview(), 250)
    }
  },
  { deep: true },
)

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

// ── Hero fragment cache ───────────────────────────────────────────────
/** Cache of server-rendered hero fragments, keyed by stable JSON of heroProps. */
const heroFragments = ref<Record<string, string>>({})

/** Pick the hero knobs that the engine uses for rendering so the cache key
 *  is consistent between ensureHeroFragments and renderSection. */
function heroProps(sec: SpaceSection): Record<string, unknown> {
  return {
    hero_style: sec.hero_style,
    decorator: sec.decorator,
    source: sec.source,
    top_bar: sec.top_bar,
    sidebar_bg: sec.sidebar_bg,
    hero_image: sec.hero_image,
    mascot_size: sec.mascot_size,
    mascot_layer: sec.mascot_layer,
    mascot_anchor: sec.mascot_anchor,
    mascot_flip: sec.mascot_flip,
  }
}

/** Fetch any missing hero fragments (one per unique props-hash). Awaited at
 *  the start of renderPreview so the cache is populated before building the body. */
async function ensureHeroFragments() {
  const heros = props.modelValue.filter(s => s.type === 'hero')
  await Promise.all(heros.map(async sec => {
    const key = JSON.stringify(heroProps(sec))
    // (Re)fetch when uncached OR a prior fetch failed (empty). Only a non-empty
    // result is cached, so a transient backend hiccup self-heals on the next
    // render instead of sticking as a blank hero.
    if (!heroFragments.value[key]) {
      const html = await heroPreview(props.theme, heroProps(sec))
      if (html) heroFragments.value[key] = html
    }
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
    if (sec.type === 'masthead') return renderMasthead()
    if (sec.type === 'hero') {
      // Drain the pool so subsequent sections see the correct offset,
      // but use the server-rendered fragment rather than the drained items.
      pool.splice(0, d === null ? pool.length : d)
      return heroFragments.value[JSON.stringify(heroProps(sec))] || '<div class="hero-stage"></div>'
    }
    const take = d === null ? pool.splice(0, pool.length) : pool.splice(0, d)
    return renderPostsSection(sec, take)
  }
  // Home: source per section type from props.
  switch (sec.type) {
    case 'hero':
      // Server-rendered fragment; placeholder shown until ensureHeroFragments resolves.
      return heroFragments.value[JSON.stringify(heroProps(sec))] || '<div class="hero-stage"></div>'
    case 'recent_posts': return renderRecentPosts(sec)
    case 'spaces': return renderSpaces(sec)
    case 'featured_posts': return renderFeaturedPosts(sec)
    case 'text': return renderText(sec)
    default: return `<div style="padding:20px;color:#999;">Unknown section: ${escHtml(sec.type)}</div>`
  }
}

function buildPreviewHtml(): PreviewDoc {
  const pool = [...(props.posts ?? [])]
  const hasMasthead = props.modelValue.some(s => s.type === 'masthead')
  // Each section in a section-wrap honoring the wrapper props.
  const sectionsBody = props.modelValue.map(sec => {
    const styles: string[] = []
    if (typeof sec.background_image === 'string' && sec.background_image)
      styles.push(`background-image:url('/media/${escHtml(sec.background_image)}');background-size:cover;background-position:center;`)
    if (typeof sec.background_color === 'string' && sec.background_color)
      styles.push(`background-color:${escHtml(sec.background_color)};`)
    return `<div class="section-wrap${sec.full_bleed ? ' section-full-bleed' : ''}"${styles.length ? ` style="${styles.join('')}"` : ''}>
      ${renderSection(sec, pool)}</div>`
  }).join('\n')

  const title = props.scope?.name ?? props.brand
  // Space auto-renders its space-header when no masthead and no instance chrome;
  // the home passes its chrome via previewHeader instead.
  const autoHeader = (props.scope && !hasMasthead && !props.previewHeader)
    ? `<div class="space-header"><h1>${escHtml(props.scope.name)}</h1>
      ${props.scope.description ? `<p class="space-header-desc">${escHtml(props.scope.description)}</p>` : ''}</div>`
    : ''
  const wrapClass = props.scope ? 'space-index' : 'home'

  // Relative asset URLs on purpose: the document is served same-origin by
  // /api/preview/html/{token}; absolute backend origins violate its CSP.
  // The doc-shell (DOCTYPE/head/theme link/theme-init/theme.js) is supplied by
  // buildPreviewDoc inside the composable — do NOT duplicate it here.
  const body = `  <div class="page-bg sakka-page" aria-hidden="true"></div>
  ${props.previewHeader ?? ''}
  <main><div class="content-wrap sakka-content"><div class="${wrapClass}">
    ${autoHeader}
    ${sectionsBody}
  </div></div></main>
  ${props.previewFooter ?? ''}`

  return {
    theme: props.theme,
    // Pass raw title — buildPreviewDoc HTML-escapes it; do NOT pre-escape.
    title: `${title} preview`,
    body,
    bodyClass: '',
    // Render the preview in the admin's working light/dark mode.
    mode: props.mode,
    // Pass raw slug — buildPreviewDoc escapes attribute values via bodyAttrs.
    bodyAttrs: {
      'data-scope': props.scope ? `space.${props.scope.slug}` : 'home',
      'data-density': 'comfy',
    },
  }
}

async function renderPreview() {
  if (props.scope === null && props.homeChrome) {
    // Server path: let the backend render the full home page 1:1 so card
    // styles, theme tokens, and chrome all match exactly what visitors see.
    const { token } = await renderHomePreview({
      sections: props.modelValue,
      nav_links: props.homeChrome.nav_links,
      header: props.homeChrome.header,
      footer: props.homeChrome.footer,
      theme: props.theme,
      mode: props.mode ?? 'light',
    })
    await frame.renderToken(token)
    return
  }
  // Client path: used for the space portal and for the home when no homeChrome
  // has been provided (e.g. in tests that only care about the client mirror).
  await ensureHeroFragments()
  await frame.render(buildPreviewHtml())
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
              <button class="icon-btn" :disabled="i === 0" :title="t('kanri.panels.sectionsEditor.moveUp')" @click="move(i, -1)">
                <span class="i-carbon-chevron-up"></span>
              </button>
              <button class="icon-btn" :disabled="i === modelValue.length - 1" :title="t('kanri.panels.sectionsEditor.moveDown')" @click="move(i, 1)">
                <span class="i-carbon-chevron-down"></span>
              </button>
              <button class="icon-btn danger" :title="t('kanri.panels.sectionsEditor.remove')" @click="removeSection(i)">
                <span class="i-carbon-trash-can"></span>
              </button>
            </span>
          </div>
          <div v-if="typeDef(sec.type)?.fields.length || layoutFields.length" class="row-fields">
            <template v-for="g in fieldGroups(typeDef(sec.type)?.fields ?? [])" :key="g.name ?? 'flat'">
              <!-- Ungrouped fields: flat in the row flow, as before. -->
              <template v-if="!g.name">
                <template v-for="f in g.fields" :key="f.name">
                  <SectionFieldRow
                    v-if="fieldVisible(sec, f)"
                    :field="f"
                    :value="sec[f.name]"
                    :theme="theme"
                    @update="onFieldUpdate(i, f, $event)"
                  />
                </template>
              </template>
              <!-- Grouped fields: a labeled disclosure per purpose group. -->
              <DisclosureSection
                v-else
                :title="g.name"
                size="sm"
                class="field-group"
                :data-group="g.name"
                :open="groupOpen(i, g, sec)"
                @update:open="openGroups[`${i}:${g.name}`] = $event"
              >
                <div class="field-group-body">
                  <template v-for="f in g.fields" :key="f.name">
                    <SectionFieldRow
                      v-if="fieldVisible(sec, f)"
                      :field="f"
                      :value="sec[f.name]"
                      :theme="theme"
                      @update="onFieldUpdate(i, f, $event)"
                    />
                  </template>
                </div>
              </DisclosureSection>
            </template>
          </div>
        </div>
        <EmptyState v-if="modelValue.length === 0" compact icon="i-carbon-row-insert">
          <p>{{ t('kanri.panels.sectionsEditor.noSections') }}</p>
        </EmptyState>
      </div>

      <div class="add-row">
        <span class="add-label">{{ t('kanri.panels.sectionsEditor.addSection') }}</span>
        <button
          v-for="t in sectionTypes"
          :key="t.name"
          class="add-chip"
          :data-testid="`portal-add-${t.name}`"
          @click="addSection(t.name)"
        >+ {{ t.label }}</button>
      </div>

      <div v-if="hasPicker" class="preset-row">
        <span class="add-label">{{ t('kanri.panels.sectionsEditor.startFromPreset') }}</span>
        <p class="muted preset-hint">{{ t('kanri.panels.sectionsEditor.presetHint') }}</p>
        <PresetPicker v-model="presetPick" :presets="presets!" />
      </div>
    </div>

    <div class="preview-col">
      <div class="preview-bar">
        <span>{{ t('kanri.panels.sectionsEditor.preview') }}</span>
        <span class="preview-theme">{{ theme }}</span>
      </div>
      <iframe
        ref="iframeA"
        class="preview-frame"
        :class="{ 'preview-frame-hidden': frameFrontIs !== 'A' }"
        :title="t('kanri.panels.sectionsEditor.previewFrameTitle')"
      ></iframe>
      <iframe
        ref="iframeB"
        class="preview-frame"
        :class="{ 'preview-frame-hidden': frameFrontIs !== 'B' }"
        :title="t('kanri.panels.sectionsEditor.previewFrameTitle')"
      ></iframe>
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
/* Purpose groups (Content / Band / Mascot) span the row; their fields flow
 * inside like the flat rows do. Field styling lives in SectionFieldRow. */
.field-group { flex-basis: 100%; }
.field-group-body { display: flex; flex-wrap: wrap; gap: 12px; }

.add-row { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin-top: 14px; }
.add-label { font-size: 11px; font-weight: 600; text-transform: uppercase; letter-spacing: .05em; color: var(--admin-muted); }
.add-chip {
  font-size: 12px; padding: 3px 10px; border-radius: 999px; cursor: pointer;
  border: 1px solid var(--admin-border); background: var(--admin-surface); color: var(--admin-fg);
}
.add-chip:hover { border-color: var(--admin-accent); color: var(--admin-accent); }

.preset-row { margin-top: 18px; padding-top: 14px; border-top: 1px solid var(--admin-border); }
.preset-hint { margin: 2px 0 8px; font-size: 12px; }

.preview-col { display: flex; flex-direction: column; min-height: 0; background: var(--admin-bg); position: relative; }
.preview-bar {
  display: flex; justify-content: space-between; align-items: center;
  padding: 8px 14px; font-size: 11px; font-weight: 600; letter-spacing: .05em;
  text-transform: uppercase; color: var(--admin-muted);
  border-bottom: 1px solid var(--admin-border);
}
.preview-theme { text-transform: none; letter-spacing: 0; font-weight: 400; }
.preview-frame { flex: 1; width: 100%; border: none; background: var(--admin-bg); }
.preview-frame-hidden { position: absolute; visibility: hidden; pointer-events: none; }
</style>
