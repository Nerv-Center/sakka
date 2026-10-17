<script lang="ts">
/**
 * Row-head summary for a posts section — "· newest {n}, {space}" (recent) or
 * "· {n} picked" (featured). Exported as a plain function (not a component
 * method) so SectionsEditor's row-head can compute it without mounting this
 * component, and so it is unit-testable without a full mount.
 *
 * Mirrors the engine's effective-source clamp: anything but the literal
 * string "featured" reads as "recent" (see resolve_home_sections's
 * effective_source match in sakka-content/src/render/pages.rs — a garbage or
 * missing source never breaks the section, it just defaults).
 */
import type { SpaceSection, SpaceInfo } from '@/api/types'

export function postsSummary(
  sec: SpaceSection,
  spaces: Pick<SpaceInfo, 'slug' | 'name'>[],
  t: (key: string, params?: Record<string, unknown>) => string,
): string {
  if (sec.source === 'featured') {
    const n = Array.isArray(sec.slugs) ? sec.slugs.length : 0
    return t('kanri.panels.postsSectionBody.summaryPicked', { n })
  }
  const n = typeof sec.count === 'number' ? sec.count : 6
  const spaceSlug = typeof sec.space === 'string' ? sec.space : ''
  const space = spaceSlug
    ? (spaces.find(s => s.slug === spaceSlug)?.name ?? spaceSlug)
    : t('kanri.panels.postsSectionBody.allSpaces')
  return t('kanri.panels.postsSectionBody.summaryRecent', { n, space })
}
</script>

<script setup lang="ts">
/**
 * PostsSectionBody — the bespoke editor body for the home's merged "posts"
 * section type (`source: "recent" | "featured"`; see
 * engine/src/api/home_sections.rs::section_type_defs). SectionsEditor swaps
 * this in for the generic def-driven field rendering whenever a row is
 * `scope === null && sec.type === 'posts'` — the section body has two intent
 * modes, not one form that rearranges its fields: an auto-filling stream
 * configured as a rule (a count + a space), and a hand-arranged shelf built
 * with a searchable picker (an ordered list of picked posts).
 *
 * IMPORTANT — do not widen that guard to "any sec.type === 'posts'": a
 * space's own section catalog (engine/src/api/spaces.rs::section_types) also
 * defines a type literally named "posts", but shaped completely differently
 * (section_style + limit — no source/count/space/slugs at all). Separate
 * registry, same name by coincidence (the engine's own comment on the space
 * hero calls out the same trap for "hero"). This component's fields only
 * make sense for the home's source-based posts type.
 *
 * Controlled like SectionsEditor itself: `modelValue` is the section object;
 * every edit spreads it into a fresh object and emits `update:modelValue` —
 * never mutates the prop in place, and never touches fields it doesn't own.
 * Switching modes only ever touches `source` — count/space/slugs from the
 * inactive mode are left in place (not cleared), so flipping back and forth
 * doesn't lose anything, mirroring how the generic renderer's `show_when`
 * hides rather than deletes.
 */
import { ref, computed, watch, nextTick, onMounted, onUnmounted } from 'vue'
import { useI18n } from 'vue-i18n'
// SpaceSection/SpaceInfo are already imported by the plain <script> block
// above — both blocks compile into one module, so re-importing them here
// would be a duplicate-identifier error.
import type { PostEntry } from '@/api/types'
import SectionFieldRow from '@/kanri/panels/SectionFieldRow.vue'

interface FieldDef {
  name: string
  label: string
  field_type: string
  default?: unknown
  options?: string[]
  control?: string
  hint?: string
}

const props = defineProps<{
  modelValue: SpaceSection
  /** The home's public post pool (HomeSectionsPage's listAllPosts()) — source
   *  for both the hand-picked search and resolving a picked slug's title. */
  posts: PostEntry[]
  /** All spaces (HomeSectionsPage's listSpaces()) — the Recent source select,
   *  and the tray/picker's "Space" label resolution. */
  spaces: Pick<SpaceInfo, 'slug' | 'name'>[]
  /** The engine's own FieldDef for 'layout' (field_type 'preset'), rendered
   *  via SectionFieldRow so the Layout control (PresetPicker) stays exactly
   *  what the generic renderer would have produced instead of a hand-rolled
   *  stand-in. Optional only for defensive/test contexts — production always
   *  has it (the 'posts' typeDef always declares a 'layout' field). */
  layoutField?: FieldDef
  selectionOnly?: boolean
  allowAll?: boolean
  defaultSpace?: string
  theme: string
}>()

const emit = defineEmits<{ (e: 'update:modelValue', v: SpaceSection): void }>()

const { t } = useI18n()

function emitUpdate(next: SpaceSection) {
  emit('update:modelValue', next)
}

// ── Mode (source) ─────────────────────────────────────────────────────
const source = computed<'recent' | 'featured'>(() => props.modelValue.source === 'featured' ? 'featured' : 'recent')

const modeOptions = computed(() => [
  { value: 'recent' as const, label: t('kanri.panels.postsSectionBody.modeRecentLabel'), desc: t('kanri.panels.postsSectionBody.modeRecentDesc') },
  { value: 'featured' as const, label: t('kanri.panels.postsSectionBody.modeFeaturedLabel'), desc: t('kanri.panels.postsSectionBody.modeFeaturedDesc') },
])

function setSource(value: 'recent' | 'featured') {
  if (source.value === value) return
  emitUpdate({ ...props.modelValue, source: value })
}

// Arrow-key nav across the two mode tiles — mirrors RadioCardGroup's
// radiogroup/radio keyboard contract. A hand-rolled tile pair, not
// RadioCardGroup itself: see the file-level comment in the template section
// below for why.
function onModeKeydown(e: KeyboardEvent) {
  const delta = e.key === 'ArrowLeft' || e.key === 'ArrowUp' ? -1
    : e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1
    : 0
  if (delta === 0) return
  e.preventDefault()
  const values = modeOptions.value.map(o => o.value)
  const idx = values.indexOf(source.value)
  const next = (idx + delta + values.length) % values.length
  setSource(values[next]!)
}

// ── Recent: the sentence rule (count + space) ───────────────────────────
const countValue = computed(() => typeof props.modelValue.count === 'number' ? props.modelValue.count : props.allowAll ? '' : 6)
function onCountChange(raw: string) {
  const next = { ...props.modelValue }
  if (raw === '') {
    // Absent = engine default (6) — mirrors SectionsEditor's setNumberField.
    delete next.count
  } else {
    const n = Number(raw)
    if (!Number.isFinite(n)) return
    next.count = n
  }
  emitUpdate(next)
}

const spaceValue = computed(() => typeof props.modelValue.space === 'string' ? props.modelValue.space : '')
function onSpaceChange(raw: string) {
  const next = { ...props.modelValue }
  // Empty must be an ABSENT key, not "": the engine filters
  // `space.slug == filter` (render/pages.rs), so an empty-string filter would
  // match no space at all instead of skipping the filter.
  if (raw === '') delete next.space
  else next.space = raw
  emitUpdate(next)
}

function spaceLabel(slug: string): string {
  return props.spaces.find(s => s.slug === slug)?.name ?? slug
}

// ── Hand-picked: the curation tray ──────────────────────────────────────
const slugsValue = computed<string[]>(() => Array.isArray(props.modelValue.slugs) ? props.modelValue.slugs as string[] : [])

/** The "space/category/post" composite path find_post_by_path expects
 *  (render/pages.rs) — the exact string a `slugs` entry stores. */
function postPath(p: PostEntry): string {
  return `${p.space}/${p.category}/${p.slug}`
}

function resolvePost(path: string): PostEntry | undefined {
  return props.posts.find(p => postPath(p) === path)
}

interface TrayRow { slug: string; post: PostEntry | undefined }
/** Pre-resolved once per render so the template never calls resolvePost
 *  twice for the same row (and so `row.post` narrows cleanly under v-if,
 *  unlike re-invoking a function in the template). */
const trayRows = computed<TrayRow[]>(() => slugsValue.value.map(slug => ({ slug, post: resolvePost(slug) })))

function moveSlug(idx: number, dir: -1 | 1) {
  const j = idx + dir
  if (j < 0 || j >= slugsValue.value.length) return
  const next = slugsValue.value.slice()
  ;[next[idx], next[j]] = [next[j]!, next[idx]!]
  emitUpdate({ ...props.modelValue, slugs: next })
}

function removeSlug(idx: number) {
  const next = slugsValue.value.slice()
  next.splice(idx, 1)
  emitUpdate({ ...props.modelValue, slugs: next })
}

// ── The inline searchable picker ────────────────────────────────────────
// A hand-rolled dropdown rather than SearchSelect.vue: SearchSelect's filter
// only matches ONE field (labelKey), but this picker must match
// title+space+category; its multi-select mode renders its OWN tag-chip UI in
// the trigger, which would fight the curation tray this component already
// owns; and it has no top-N cap. Real API mismatches, not a style preference
// — see SearchSelect.vue's `filtered` computed. The search-input +
// arrow-key-highlight + enter-to-choose INTERACTION still mirrors
// SearchSelect's, per the design brief.
const PICKER_MAX = 8
const pickerOpen = ref(false)
const pickerQuery = ref('')
const pickerHighlight = ref(0)
const pickerInputEl = ref<HTMLInputElement | null>(null)
const rootEl = ref<HTMLElement | null>(null)

interface PickerHit { path: string; title: string; meta: string; blob: string }

const pickerHits = computed<PickerHit[]>(() => {
  const already = new Set(slugsValue.value)
  const candidates: PickerHit[] = props.posts
    .filter(p => !already.has(postPath(p)))
    .map(p => {
      const space = spaceLabel(p.space)
      return { path: postPath(p), title: p.title, meta: `${space} · ${p.category}`, blob: `${p.title} ${space} ${p.category}`.toLowerCase() }
    })
  const q = pickerQuery.value.trim().toLowerCase()
  const filtered = q ? candidates.filter(c => c.blob.includes(q)) : candidates
  return filtered.slice(0, PICKER_MAX)
})

watch(pickerQuery, () => { pickerHighlight.value = 0 })

function togglePicker() {
  pickerOpen.value = !pickerOpen.value
  if (pickerOpen.value) {
    pickerQuery.value = ''
    pickerHighlight.value = 0
    nextTick(() => pickerInputEl.value?.focus())
  }
}

function closePicker() {
  pickerOpen.value = false
  pickerQuery.value = ''
  pickerHighlight.value = 0
}

function choosePick(hit: PickerHit) {
  emitUpdate({ ...props.modelValue, slugs: [...slugsValue.value, hit.path] })
  pickerQuery.value = ''
  pickerHighlight.value = 0
  // Stay open — picking several posts in a row shouldn't require reopening.
  nextTick(() => pickerInputEl.value?.focus())
}

function onPickerKeydown(e: KeyboardEvent) {
  if (e.key === 'ArrowDown') {
    e.preventDefault()
    if (pickerHits.value.length) pickerHighlight.value = Math.min(pickerHighlight.value + 1, pickerHits.value.length - 1)
  } else if (e.key === 'ArrowUp') {
    e.preventDefault()
    pickerHighlight.value = Math.max(pickerHighlight.value - 1, 0)
  } else if (e.key === 'Enter') {
    e.preventDefault()
    const hit = pickerHits.value[pickerHighlight.value]
    if (hit) choosePick(hit)
  } else if (e.key === 'Escape') {
    e.preventDefault()
    closePicker()
  }
}

function onDocumentMousedown(e: MouseEvent) {
  if (pickerOpen.value && rootEl.value && !rootEl.value.contains(e.target as Node)) closePicker()
}
onMounted(() => document.addEventListener('mousedown', onDocumentMousedown))
onUnmounted(() => document.removeEventListener('mousedown', onDocumentMousedown))

// ── Shared: layout + title ──────────────────────────────────────────────
function onLayoutUpdate(value: string | number | boolean) {
  emitUpdate({ ...props.modelValue, layout: value })
}

const titleValue = computed(() => typeof props.modelValue.title === 'string' ? props.modelValue.title : '')
const titlePlaceholder = computed(() => source.value === 'featured'
  ? t('kanri.panels.postsSectionBody.titlePlaceholderFeatured')
  : t('kanri.panels.postsSectionBody.titlePlaceholderRecent'))
function onTitleChange(raw: string) {
  emitUpdate({ ...props.modelValue, title: raw })
}
</script>

<template>
  <div ref="rootEl" class="posts-body" data-testid="posts-section-body">
    <!-- Mode tiles: hand-rolled (not RadioCardGroup) — RadioCardGroup stacks
         full-width options vertically with a per-option detail slot nested
         under the selected card; this needs a compact 2-up grid with ONE
         shared body pane below BOTH tiles. Reusing it would mean fighting its
         layout via :deep() overrides, so this mirrors its visual/interaction
         pattern (radio dot, border+bg highlight, arrow-key nav) locally. -->
    <div
      v-if="!selectionOnly"
      class="modes"
      role="radiogroup"
      :aria-label="t('kanri.panels.postsSectionBody.modeGroupLabel')"
      @keydown="onModeKeydown"
    >
      <button
        v-for="opt in modeOptions"
        :key="opt.value"
        type="button"
        role="radio"
        :aria-checked="source === opt.value"
        class="mode"
        :class="{ on: source === opt.value }"
        :data-testid="`posts-mode-${opt.value}`"
        @click="setSource(opt.value)"
      >
        <span class="m-title"><span class="m-dot"></span>{{ opt.label }}</span>
        <span class="m-desc">{{ opt.desc }}</span>
      </button>
    </div>

    <div v-if="source === 'recent'" class="body-pane" data-testid="posts-recent-body">
      <p class="sentence">
        {{ t('kanri.panels.postsSectionBody.recentSentencePre') }}
        <input
          class="slot n"
          type="number"
          min="1"
          max="100"
          :aria-label="t('kanri.panels.postsSectionBody.countInputLabel')"
          data-testid="posts-count-input"
          :value="countValue"
          :placeholder="allowAll ? t('kanri.panels.postsSectionBody.allPosts') : undefined"
          @change="onCountChange(($event.target as HTMLInputElement).value)"
        >
        {{ t('kanri.panels.postsSectionBody.recentSentencePost') }}
        <select
          class="slot"
          :aria-label="t('kanri.panels.postsSectionBody.spaceSelectLabel')"
          data-testid="posts-space-select"
          :value="spaceValue"
          @change="onSpaceChange(($event.target as HTMLSelectElement).value)"
        >
          <option value="">{{ defaultSpace ? spaceLabel(defaultSpace) : t('kanri.panels.postsSectionBody.allSpaces') }}</option>
          <option v-for="sp in spaces" :key="sp.slug" :value="sp.slug">{{ sp.name }}</option>
        </select>
      </p>
      <slot name="recent-filters" />
      <div class="ghost-strip" aria-hidden="true">
        <div class="ghost-card"><div class="g-bar"></div><div class="g-bar short"></div></div>
        <div class="ghost-card"><div class="g-bar"></div><div class="g-bar short"></div></div>
        <div class="ghost-card"><div class="g-bar"></div><div class="g-bar short"></div></div>
      </div>
      <p class="auto-note"><span class="pulse" aria-hidden="true"></span>{{ t('kanri.panels.postsSectionBody.autoNote') }}</p>
    </div>

    <div v-else class="body-pane" data-testid="posts-picked-body">
      <div class="tray" data-testid="posts-tray">
        <div v-for="(row, idx) in trayRows" :key="`${row.slug}-${idx}`" class="pick" data-testid="posts-pick-row">
          <span class="p-grip" aria-hidden="true"><span class="i-carbon-draggable"></span></span>
          <span class="p-thumb" aria-hidden="true"></span>
          <div v-if="row.post" class="p-info">
            <div class="p-title">{{ row.post.title }}</div>
            <div class="p-meta">{{ spaceLabel(row.post.space) }} · {{ row.post.category }}</div>
          </div>
          <div v-else class="p-info">
            <div class="p-title">{{ row.slug }}</div>
            <div class="p-meta p-meta--missing" data-testid="posts-pick-not-found">{{ t('kanri.panels.postsSectionBody.notFound') }}</div>
          </div>
          <span class="p-actions">
            <button type="button" class="icon-btn" :disabled="idx === 0" :title="t('kanri.panels.postsSectionBody.moveUp')" @click="moveSlug(idx, -1)"><span class="i-carbon-chevron-up"></span></button>
            <button type="button" class="icon-btn" :disabled="idx === trayRows.length - 1" :title="t('kanri.panels.postsSectionBody.moveDown')" @click="moveSlug(idx, 1)"><span class="i-carbon-chevron-down"></span></button>
            <button type="button" class="icon-btn danger" :title="t('kanri.panels.postsSectionBody.remove')" @click="removeSlug(idx)"><span class="i-carbon-trash-can"></span></button>
          </span>
        </div>

        <button type="button" class="add-pick" data-testid="posts-add-pick" @click="togglePicker">
          {{ t('kanri.panels.postsSectionBody.addAPost') }}
        </button>

        <div v-if="pickerOpen" class="picker" data-testid="posts-picker">
          <input
            ref="pickerInputEl"
            v-model="pickerQuery"
            type="text"
            :placeholder="t('kanri.panels.postsSectionBody.searchPosts')"
            data-testid="posts-picker-input"
            @keydown="onPickerKeydown"
          >
          <div
            v-for="(hit, idx) in pickerHits"
            :key="hit.path"
            class="hit"
            :class="{ hl: idx === pickerHighlight }"
            data-testid="posts-picker-hit"
            @mousedown.prevent="choosePick(hit)"
            @mouseenter="pickerHighlight = idx"
          >
            <span>{{ hit.title }}</span>
            <span class="h-meta">{{ hit.meta }}</span>
          </div>
          <div v-if="pickerHits.length === 0" class="hit-empty">{{ t('kanri.panels.postsSectionBody.noResults') }}</div>
        </div>
      </div>
      <p class="order-note">{{ t('kanri.panels.postsSectionBody.shownInOrder') }}</p>
    </div>

    <div v-if="!selectionOnly" class="shared">
      <SectionFieldRow
        v-if="layoutField"
        :field="layoutField"
        :value="modelValue.layout"
        :theme="theme"
        @update="onLayoutUpdate"
      />
      <div class="f">
        <label>{{ t('kanri.panels.postsSectionBody.titleLabel') }}</label>
        <input
          type="text"
          class="title-input"
          data-testid="posts-title-input"
          :placeholder="titlePlaceholder"
          :value="titleValue"
          @change="onTitleChange(($event.target as HTMLInputElement).value)"
        >
      </div>
    </div>
  </div>
</template>

<style scoped>
.posts-body { flex-basis: 100%; display: flex; flex-direction: column; }

/* ── Mode tiles ─────────────────────────────────────────────────────── */
.modes { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
.mode {
  text-align: left; cursor: pointer; border-radius: 8px; padding: 10px 12px;
  border: 1px solid var(--admin-border); background: var(--admin-surface);
  transition: border-color .15s, background .15s;
  font: inherit; color: inherit;
}
.mode .m-title { font-size: 12.5px; font-weight: 600; display: flex; align-items: center; gap: 7px; }
.mode .m-dot {
  width: 13px; height: 13px; border-radius: 50%; border: 1.5px solid var(--admin-muted);
  display: inline-block; flex-shrink: 0;
}
.mode .m-desc { font-size: 11.5px; color: var(--admin-muted); margin-top: 3px; padding-left: 20px; }
.mode.on { border-color: var(--admin-accent); background: var(--admin-accent-soft); }
.mode.on .m-dot { border-color: var(--admin-accent); box-shadow: inset 0 0 0 3.5px var(--admin-accent); }

.body-pane { margin-top: 14px; animation: posts-body-fadein .18s ease; }
@keyframes posts-body-fadein { from { opacity: 0; transform: translateY(2px); } to { opacity: 1; } }
@media (prefers-reduced-motion: reduce) {
  .body-pane { animation: none; }
}

/* ── Recent: sentence + self-filling ghost strip ───────────────────── */
.sentence { font-size: 13.5px; display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
.sentence .slot {
  border: 1px solid var(--admin-border); background: var(--admin-bg);
  border-radius: 6px; padding: 2px 8px; font-size: 12.5px; color: var(--admin-fg); font: inherit;
}
.slot.n { width: 48px; text-align: center; }
.ghost-strip { display: grid; grid-template-columns: repeat(3, 1fr); gap: 8px; margin-top: 12px; }
.ghost-card { border: 1px dashed var(--admin-border); border-radius: 7px; padding: 9px 10px; background: var(--admin-bg); }
.ghost-card .g-bar { height: 7px; border-radius: 4px; background: var(--admin-border); margin-bottom: 6px; }
.ghost-card .g-bar.short { width: 55%; margin-bottom: 0; }
.auto-note { font-size: 11.5px; color: var(--admin-muted); margin-top: 8px; display: flex; align-items: center; gap: 6px; }
.pulse {
  width: 7px; height: 7px; border-radius: 50%; background: var(--admin-accent); flex-shrink: 0;
  animation: posts-pulse 2.4s ease-in-out infinite;
}
@keyframes posts-pulse { 0%, 100% { opacity: .35; } 50% { opacity: 1; } }
@media (prefers-reduced-motion: reduce) {
  .pulse { animation: none; opacity: .7; }
}

/* ── Hand-picked: curation tray + picker ────────────────────────────── */
.tray { display: flex; flex-direction: column; gap: 6px; }
.pick {
  display: flex; align-items: center; gap: 10px; border: 1px solid var(--admin-border);
  border-radius: 7px; padding: 7px 9px; background: var(--admin-bg);
}
.p-thumb {
  width: 34px; height: 26px; border-radius: 5px; background: var(--admin-border);
  flex-shrink: 0; border: 1px solid var(--admin-border);
}
.p-info { flex: 1; min-width: 0; }
.p-title { font-size: 12.5px; font-weight: 600; color: var(--admin-fg); }
.p-meta { font-size: 11px; color: var(--admin-muted); }
.p-meta--missing { font-style: italic; }
.p-actions { margin-left: auto; display: flex; gap: 2px; flex-shrink: 0; }
.p-grip { color: var(--admin-muted); font-size: 12px; flex-shrink: 0; display: flex; align-items: center; }

.icon-btn {
  width: 24px; height: 24px; display: flex; align-items: center; justify-content: center;
  background: transparent; border: none; border-radius: 5px; cursor: pointer;
  color: var(--admin-muted); font-size: 13px;
}
.icon-btn:hover { background: var(--admin-accent-soft, #eef2ff); color: var(--admin-accent); }
.icon-btn.danger:hover { color: #b91c1c; background: #fef2f2; }
.icon-btn:disabled { opacity: .3; cursor: default; }

.add-pick {
  border: 1px dashed var(--admin-border); border-radius: 7px; padding: 9px;
  background: transparent; color: var(--admin-muted); font-size: 12.5px; cursor: pointer;
  text-align: center; transition: color .15s, border-color .15s; font: inherit;
}
.add-pick:hover { color: var(--admin-accent); border-color: var(--admin-accent); }
.order-note { font-size: 11.5px; color: var(--admin-muted); margin-top: 8px; }

.picker {
  margin-top: 8px; border: 1px solid var(--admin-accent); border-radius: 8px;
  background: var(--admin-surface); overflow: hidden;
  box-shadow: 0 6px 18px rgb(0 0 0 / .08);
}
.picker input {
  width: 100%; border: none; outline: none; padding: 9px 12px; font-size: 13px;
  background: transparent; color: var(--admin-fg); border-bottom: 1px solid var(--admin-border);
  box-sizing: border-box; font-family: inherit;
}
/* Replaces the browser default outline (removed above) with the same
 * ring-on-accent pairing SearchSelect.vue uses for its own search input —
 * inset via a negative offset (not SearchSelect's box-shadow ring) because
 * .picker clips overflow, and an outset ring would be cut off by that. */
.picker input:focus-visible {
  outline: 2px solid var(--admin-accent);
  outline-offset: -2px;
}
.picker .hit { display: flex; align-items: baseline; gap: 8px; padding: 7px 12px; cursor: pointer; font-size: 12.5px; }
.picker .hit:hover, .picker .hit.hl { background: var(--admin-accent-soft); }
.picker .hit .h-meta { font-size: 11px; color: var(--admin-muted); }
.picker .hit-empty { padding: 9px 12px; font-size: 12px; color: var(--admin-muted); }

/* ── Shared settings ──────────────────────────────────────────────── */
.shared { display: flex; flex-wrap: wrap; gap: 12px; margin-top: 14px; padding-top: 11px; border-top: 1px solid var(--admin-border); }
.f { display: flex; flex-direction: column; gap: 3px; }
.f label { font-size: 11px; font-weight: 600; color: var(--admin-muted); }
.title-input {
  font-size: 12.5px; padding: 4px 8px; border-radius: 6px;
  border: 1px solid var(--admin-border); background: var(--admin-bg); color: var(--admin-fg);
  min-width: 140px; font-family: inherit; box-sizing: border-box;
}
</style>
