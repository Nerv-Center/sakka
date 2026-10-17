<script setup lang="ts">
/**
 * SectionsEditor — the scope-aware section-editing core shared by both portal
 * editors (the instance home portal and the per-space portal). It owns the
 * section-list CRUD, the per-section themed live preview, and the preview
 * pipeline; it does NOT fetch or persist — the shells own those and pass the
 * sections via v-model (controlled).
 *
 * The client-side RENDER below is space-only: a space (`scope != null`) drains
 * one shared post pool section-by-section by `demand(sec)` (mirrors the
 * engine's section_post_demand); hero sections still fetch a server-rendered
 * fragment via the hero-preview endpoint (faithful to the real partial). The
 * home (`scope == null`) never reaches these renderers — HomeSectionsPage
 * always supplies `homeChrome`, so `renderPreview` takes the server render
 * path (`renderHomePreview` → `frame.renderToken`) and renders the full page
 * 1:1 exactly as visitors see it.
 *
 * Page chrome (header/footer) is passed as `previewHeader`/`previewFooter`
 * props rather than hardcoded: the home passes its instance chrome HTML, the
 * space passes nothing and the space-header auto-renders as before.
 *
 * Row edits mutate known fields only and never rebuild section objects, so
 * props this editor has no controls for (full_bleed, background_image,
 * background_color on the section wrapper) survive a round-trip.
 */
import { ref, computed, watch, onMounted, onBeforeUnmount, nextTick } from 'vue'
import { useI18n } from 'vue-i18n'
import { useEditorPanes } from '@/composables/useEditorPanes'
import EditorViewSwitch from '@/components/ui/EditorViewSwitch.vue'
import BaseModal from '@/components/ui/BaseModal.vue'
import type { SpaceInfo, SpaceSection, SpaceSectionTypeDef, PostEntry } from '@/api/types'
import { heroPreview, renderHomePreview } from '@/api/client'
import { escHtml } from '@/kanri/portal/esc'
import PreviewStatus from '@/components/ui/PreviewStatus.vue'
import { usePreviewFrame, type PreviewDoc } from '@/composables/usePreviewFrame'
import SectionFieldRow from '@/kanri/panels/SectionFieldRow.vue'
import PostsSectionBody, { postsSummary } from '@/kanri/panels/PostsSectionBody.vue'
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
  readonly?: boolean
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
const { editorRoot, compact, activePane, showControls, showPreview } = useEditorPanes()
const sectionScroll = ref<HTMLElement | null>(null)
const addPickerOpen = ref(false)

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
  if (props.readonly) return
  emit('update:modelValue', next)
}

function typeDef(name: string): SpaceSectionTypeDef | undefined {
  return props.sectionTypes.find(t => t.name === name)
}

// ── Section list editing (CRUD) ──────────────────────────────────────
async function addSection(typeName: string) {
  if (props.readonly || !typeDef(typeName)) return
  const newIndex = props.modelValue.length
  const sec: SpaceSection = { type: typeName }
  const fields = [...(typeDef(typeName)?.fields ?? []), ...props.layoutFields]
  for (const f of fields) {
    if (f.default !== undefined) sec[f.name] = JSON.parse(JSON.stringify(f.default))
  }
  pendingImmediate.value = true
  commit([...props.modelValue, sec])
  addPickerOpen.value = false
  await nextTick()
  // The parent owns v-model. Focus only after it has accepted the added row.
  const scroller = sectionScroll.value
  const row = scroller?.querySelectorAll<HTMLElement>('[data-testid="portal-section-row"]').item(newIndex)
  if (!scroller || !row) return
  row.focus({ preventScroll: true })
  // Scroll this pane only; preserve the preview and outer workspace positions.
  scroller.scrollTop += row.getBoundingClientRect().top - scroller.getBoundingClientRect().top - 12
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

/** True for a row PostsSectionBody owns: the home's merged "posts" type
 *  (source: recent|featured). A space's own section catalog also defines a
 *  type literally named "posts", but shaped completely differently
 *  (section_style + limit, no source) — a distinct registry that happens to
 *  share the name (see PostsSectionBody's file comment). Single source of
 *  truth for that guard — used by the template, effectiveTypeFields, and
 *  rowSummary alike, so it can't drift between them. */
function isHomePostsSection(sec: SpaceSection): boolean {
  return props.scope === null && sec.type === 'posts'
}

/** The bespoke posts body (PostsSectionBody) emits the whole next section
 *  object rather than one field at a time — same commit() contract as every
 *  other mutator here, just pre-assembled by the child instead of built
 *  field by field. */
function onPostsUpdate(i: number, next: SpaceSection) {
  const nextList = props.modelValue.slice()
  nextList[i] = next
  commit(nextList)
}

/** The fields SectionsEditor renders generically for a row: every type's
 *  fields, except the home posts type, which PostsSectionBody owns entirely
 *  (source/layout/title/count/space/slugs). Shared layoutFields (the Band
 *  group) are still appended by fieldGroups() regardless, so a posts row
 *  keeps its full_bleed/sticky controls — this only strips the type-specific
 *  ones that PostsSectionBody now renders itself. */
function effectiveTypeFields(sec: SpaceSection): FieldDef[] {
  if (isHomePostsSection(sec)) return []
  return typeDef(sec.type)?.fields ?? []
}

/** Row-head summary text for a posts row ("· newest 6, all spaces" /
 *  "· 2 picked") — empty for every other row. */
function rowSummary(sec: SpaceSection): string {
  if (!isHomePostsSection(sec)) return ''
  return postsSummary(sec, props.spaces, t)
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
const { frontIs: frameFrontIs, status: previewStatus, hasPreview } = frame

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
async function ensureHeroFragments(signal: AbortSignal) {
  const heros = props.modelValue.filter(s => s.type === 'hero')
  await Promise.all(heros.map(async sec => {
    const key = JSON.stringify(heroProps(sec))
    // (Re)fetch when uncached OR a prior fetch failed (empty). Only a non-empty
    // result is cached, so a transient backend hiccup self-heals on the next
    // render instead of sticking as a blank hero.
    if (!heroFragments.value[key]) {
      const html = await heroPreview(props.theme, heroProps(sec), signal)
      if (html && !signal.aborted) heroFragments.value[key] = html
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

// ── Render dispatch (shared) ─────────────────────────────────────────
/** Render one section. `pool` is the space's shared post pool (drained here by
 *  demand). Space-only: the home never reaches this function client-side —
 *  HomeSectionsPage always supplies `homeChrome`, so `renderPreview` takes the
 *  server render path (`renderHomePreview` → `frame.renderToken`) instead. */
function renderSection(sec: SpaceSection, pool: PostEntry[]): string {
  if (!props.scope) return ''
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
    await frame.renderToken(async signal => {
      const { token } = await renderHomePreview({
        sections: props.modelValue,
        nav_links: props.homeChrome!.nav_links,
        header: props.homeChrome!.header,
        footer: props.homeChrome!.footer,
        theme: props.theme,
        mode: props.mode ?? 'light',
      }, signal)
      return token
    })
    return
  }
  // Client path: the space portal's only path (it has no server-render
  // endpoint). The home only falls through here if homeChrome is omitted,
  // which HomeSectionsPage never does in production; renderSection is
  // space-only, so home sections render nothing in that (test-only) case.
  await frame.render(async signal => {
    await ensureHeroFragments(signal)
    return buildPreviewHtml()
  })
}

onMounted(() => {
  // First paint once the iframe is mounted.
  previewTimer = setTimeout(() => renderPreview(), 0)
})
onBeforeUnmount(() => clearTimeout(previewTimer))
</script>

<template>
  <div ref="editorRoot" class="sections-editor" :class="{ 'sections-editor-compact': compact }">
    <EditorViewSwitch v-if="compact" v-model="activePane" />
    <div class="sections-body">
    <div v-show="showControls" class="editor-col" data-testid="editor-controls">
      <div class="section-toolbar">
        <h2 class="section-toolbar-title">{{ t('kanri.panels.sectionsEditor.sections') }} <span class="section-count">{{ modelValue.length }}</span></h2>
        <button type="button" class="btn-primary add-section-button" data-testid="portal-add-section"
          :disabled="readonly || !sectionTypes.length" aria-haspopup="dialog" @click="addPickerOpen = true">
          <span class="i-carbon-add" aria-hidden="true"></span>{{ t('kanri.panels.sectionsEditor.addSection') }}
        </button>
      </div>
      <div ref="sectionScroll" class="editor-scroll" data-testid="portal-section-scroll">
      <div class="sections" data-testid="portal-sections">
        <div
          v-for="(sec, i) in modelValue"
          :key="i"
          class="section-row"
          data-testid="portal-section-row"
          tabindex="-1" role="group" :aria-label="typeDef(sec.type)?.label ?? sec.type"
        >
          <div class="row-head">
            <span class="row-label">
              {{ typeDef(sec.type)?.label ?? sec.type }}
              <span v-if="rowSummary(sec)" class="row-summary">{{ rowSummary(sec) }}</span>
            </span>
            <span class="row-actions">
              <button class="icon-btn" :disabled="readonly || i === 0" :title="t('kanri.panels.sectionsEditor.moveUp')" @click="move(i, -1)">
                <span class="i-carbon-chevron-up"></span>
              </button>
              <button class="icon-btn" :disabled="readonly || i === modelValue.length - 1" :title="t('kanri.panels.sectionsEditor.moveDown')" @click="move(i, 1)">
                <span class="i-carbon-chevron-down"></span>
              </button>
              <button :disabled="readonly" class="icon-btn danger" :title="t('kanri.panels.sectionsEditor.remove')" @click="removeSection(i)">
                <span class="i-carbon-trash-can"></span>
              </button>
            </span>
          </div>
          <div v-if="typeDef(sec.type)?.fields.length || layoutFields.length" class="row-fields">
            <fieldset v-if="isHomePostsSection(sec)" :disabled="readonly" class="edit-fields">
              <PostsSectionBody
                :model-value="sec"
              :posts="posts"
              :spaces="spaces"
              :layout-field="typeDef('posts')?.fields.find(f => f.name === 'layout')"
              :theme="theme"
                @update:model-value="onPostsUpdate(i, $event)"
              />
            </fieldset>
            <template v-for="g in fieldGroups(effectiveTypeFields(sec))" :key="g.name ?? 'flat'">
              <!-- Ungrouped fields: flat in the row flow, as before. -->
              <fieldset v-if="!g.name" :disabled="readonly" class="edit-fields flat-fields">
                <template v-for="f in g.fields" :key="f.name">
                  <SectionFieldRow
                    v-if="fieldVisible(sec, f)"
                    :field="f"
                    :value="sec[f.name]"
                    :theme="theme"
                    @update="onFieldUpdate(i, f, $event)"
                  />
                </template>
              </fieldset>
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
                <fieldset :disabled="readonly" class="field-group-body edit-fields">
                  <template v-for="f in g.fields" :key="f.name">
                    <SectionFieldRow
                      v-if="fieldVisible(sec, f)"
                      :field="f"
                      :value="sec[f.name]"
                      :theme="theme"
                      @update="onFieldUpdate(i, f, $event)"
                    />
                  </template>
                </fieldset>
              </DisclosureSection>
            </template>
          </div>
        </div>
        <EmptyState v-if="modelValue.length === 0" compact icon="i-carbon-row-insert">
          <p>{{ t('kanri.panels.sectionsEditor.noSections') }}</p>
        </EmptyState>
      </div>

      <div v-if="hasPicker" class="preset-row">
        <span class="add-label">{{ t('kanri.panels.sectionsEditor.startFromPreset') }}</span>
        <p class="muted preset-hint">{{ t('kanri.panels.sectionsEditor.presetHint') }}</p>
        <fieldset :disabled="readonly" class="edit-fields"><PresetPicker v-model="presetPick" :presets="presets!" /></fieldset>
      </div>
      </div>
    </div>

    <div v-show="showPreview" class="preview-col" :aria-busy="previewStatus === 'loading'" data-testid="editor-preview">
      <div class="preview-bar">
        <span>{{ t('kanri.panels.sectionsEditor.preview') }}</span>
        <span class="preview-theme">{{ theme }}</span>
      </div>
      <PreviewStatus :status="previewStatus" :has-preview="hasPreview" @retry="renderPreview" />
      <iframe
        ref="iframeA"
        sandbox="allow-scripts"
        class="preview-frame"
        :class="{ 'preview-frame-hidden': !hasPreview || frameFrontIs !== 'A' }"
        :title="t('kanri.panels.sectionsEditor.previewFrameTitle')"
      ></iframe>
      <iframe
        ref="iframeB"
        sandbox="allow-scripts"
        class="preview-frame"
        :class="{ 'preview-frame-hidden': !hasPreview || frameFrontIs !== 'B' }"
        :title="t('kanri.panels.sectionsEditor.previewFrameTitle')"
      ></iframe>
    </div>
    </div>
    <BaseModal v-if="addPickerOpen && !readonly" :title="t('kanri.panels.sectionsEditor.addSection')"
      width="440px" initial-focus="[data-section-choice]" @close="addPickerOpen = false">
      <div class="section-picker">
        <p class="section-picker-hint">{{ t('kanri.panels.sectionsEditor.addHint') }}</p>
        <div class="section-choices">
          <button v-for="sectionType in sectionTypes" :key="sectionType.name" type="button"
            class="section-choice" data-section-choice :data-testid="`portal-add-${sectionType.name}`"
            @click="addSection(sectionType.name)">
            <span class="i-carbon-add" aria-hidden="true"></span><span>{{ sectionType.label }}</span>
          </button>
        </div>
      </div>
    </BaseModal>
  </div>
</template>

<style scoped>
.edit-fields { border: 0; padding: 0; margin: 0; min-width: 0; }
.sections-editor {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-width: 0;
  gap: 0;
  height: 100%;
  min-height: 0;
}

.sections-body { display: grid; grid-template-columns: minmax(330px, 420px) minmax(0, 1fr); flex: 1; min-height: 0; min-width: 0; }
.editor-col {
  min-width: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  border-right: 1px solid var(--admin-border);
  min-height: 0;
}
.editor-scroll { flex: 1; min-height: 0; min-width: 0; overflow-y: auto; padding: 16px 22px 28px 28px; }
.section-toolbar { flex: 0 0 auto; display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: .5rem; padding: .75rem 1rem; border-bottom: 1px solid var(--admin-border); background: var(--admin-surface); }
.section-toolbar-title { margin: 0; display: flex; align-items: center; gap: .5rem; font-size: .8125rem; font-weight: 600; color: var(--admin-fg); }
.section-count { color: var(--admin-muted); font-size: .75rem; font-weight: 400; }
.add-section-button { display: inline-flex; align-items: center; justify-content: center; gap: .375rem; min-height: 2.75rem; white-space: nowrap; }
.section-row:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
.section-picker { padding: 1rem; }
.section-picker-hint { margin: 0 0 1rem; color: var(--admin-muted); font-size: .8125rem; }
.section-choices { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 10rem), 1fr)); gap: .5rem; }
.section-choice { display: flex; align-items: center; gap: .75rem; min-height: 3.5rem; padding: .75rem; border: 1px solid var(--admin-border); border-radius: .5rem; background: var(--admin-bg); color: var(--admin-fg); font: inherit; font-size: .875rem; text-align: left; overflow-wrap: anywhere; cursor: pointer; }
.section-choice > span:first-child { flex-shrink: 0; color: var(--admin-accent); }
.section-choice:hover { background: var(--admin-accent-soft); border-color: var(--admin-accent); }
.section-choice:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 2px; }
.muted { color: var(--admin-muted); font-size: 13px; }

.sections { display: flex; flex-direction: column; gap: 8px; }
.section-row {
  border: 1px solid var(--admin-border); border-radius: 8px;
  padding: 9px 12px; background: var(--admin-surface);
}
.row-head { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: .375rem; }
.row-label { font-size: 13px; font-weight: 600; color: var(--admin-fg); }
.row-summary { font-size: 11.5px; color: var(--admin-muted); margin-left: 8px; font-weight: 400; }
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

.add-label { font-size: 11px; color: var(--admin-muted); text-transform: uppercase; letter-spacing: .05em; }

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
.preview-col { min-width: 0; }
.preview-theme { overflow-wrap: anywhere; }
.row-fields > fieldset { width: 100%; }
.flat-fields { display: flex; flex-wrap: wrap; gap: 16px; }
.sections-editor-compact .sections-body { grid-template-columns: minmax(0, 1fr); }
.sections-editor-compact .editor-col { border-right: 0; }
.sections-editor-compact .editor-scroll { padding: .75rem; }
.sections-editor-compact .section-toolbar { padding: .5rem .75rem; }
.sections-editor-compact .row-label { overflow-wrap: anywhere; }
.sections-editor-compact .row-actions { margin-left: auto; }
.sections-editor-compact .icon-btn { width: 2.75rem; height: 2.75rem; }
</style>
