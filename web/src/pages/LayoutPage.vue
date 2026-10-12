<script setup lang="ts">
import { ref, computed, watch, type Ref } from 'vue'
import { useI18n } from 'vue-i18n'
import EditorToolbarNav from '@/components/ui/EditorToolbarNav.vue'
import { getLayout, updateLayout, triggerBuild } from '@/api/client'
import type { LayoutValues, LayoutState, LayoutPatch, LayoutSource } from '@/api/client'
import { useSaveState } from '@/composables/useSaveState'
import { usePageLoad } from '@/composables/usePageLoad'
import UiEditor from '@/components/ui/UiEditor.vue'
import type { UiEditorGroup } from '@/components/ui/UiEditor.vue'
import FixturePreview from '@/components/ui/FixturePreview.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'
import DisclosureSection from '@/components/ui/DisclosureSection.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'

const { t } = useI18n()

const groups = computed<UiEditorGroup[]>(() => [
  { key: 'layout', label: t('pages.layoutPage.title'), icon: 'i-carbon-fit-to-width' },
])
const activeGroup = ref('layout')
const behaviorOpen = ref(false)
const showGuides = ref(true)
const section = ref<'page' | 'cards'>('page')
const cardDetailsOpen = ref(false)
const previewColumns = ref<number | null>(null)
function _handleSection(value: 'page' | 'cards') {
  section.value = value
  previewTab.value = value === 'cards' ? 'cards' : 'blog'
  setHighlight(value === 'cards' ? 'grid-min-width' : 'max-width')
}
function _handleFollowsPage(event: Event) {
  postFollowsPage.value = (event.target as HTMLInputElement).checked
  if (postFollowsPage.value) {
    // Discard only an invalid numeric draft; retain the last valid custom width.
    _onValidity('post_width', true)
    fieldDraftVersions.value.post_width = (fieldDraftVersions.value.post_width ?? 0) + 1
  }
}
function controlVisible(field: WidthField) {
  return field === 'grid_min_width' ? section.value === 'cards' && cardDetailsOpen.value
    : section.value === 'page' && (field !== 'post_width' || !postFollowsPage.value)
}
const previewTab = ref('blog')
const editorRef = ref<InstanceType<typeof UiEditor> | null>(null)
const invalidFields = ref(new Set<Field>())
const draftVersion = ref(0)
const fieldDraftVersions = ref<Partial<Record<Field, number>>>({})
const rootRem = ref(16)
const previewOverflow = ref(0)
type WidthField = 'max_width' | 'post_width' | 'grid_min_width'
const widthControls = computed(() => [
  { field: 'max_width' as WidthField, label: 'contentMaxWidth', min: 20, max: 120, target: 'max-width' },
  { field: 'post_width' as WidthField, label: 'readingWidth', min: 20, max: 120, target: 'post-width' },
  { field: 'grid_min_width' as WidthField, label: 'cardGridDensity', min: 10, max: 28, target: 'grid-min-width' },
])
function _onValidity(field: Field, valid: boolean) {
  const next = new Set(invalidFields.value)
  if (valid) next.delete(field)
  else next.add(field)
  invalidFields.value = next
}
function _handleWidth(field: WidthField, value: number) {
  ;(refByField[field] as Ref<number>).value = value
}

const building = ref(false)

// Site-wide
const maxWidth = ref(48)
const stickyNav = ref(false)
const gridMinWidth = ref(16)
const gridMaxColumns = ref(0)
const postFollowsPage = ref(false)
// Posts
const postWidth = ref(42)
const toc = ref('floating')
const showTags = ref(true)
const showDate = ref(true)

// The cascade: where each value comes from + what reset restores.
const FIELDS = [
  'max_width', 'sticky_nav', 'grid_min_width', 'grid_max_columns', 'post_follows_page',
  'post_width', 'toc', 'show_tags', 'show_date',
] as const
type Field = (typeof FIELDS)[number]
const refByField: Record<Field, Ref<number> | Ref<boolean> | Ref<string>> = {
  grid_max_columns: gridMaxColumns, post_follows_page: postFollowsPage,
  max_width: maxWidth, sticky_nav: stickyNav, grid_min_width: gridMinWidth,
  post_width: postWidth, toc, show_tags: showTags, show_date: showDate,
}
const sources = ref<Record<Field, LayoutSource>>({
  grid_max_columns: 'builtin', post_follows_page: 'builtin',
  max_width: 'builtin', sticky_nav: 'builtin', grid_min_width: 'builtin',
  post_width: 'builtin', toc: 'builtin', show_tags: 'builtin', show_date: 'builtin',
})
const inherited = ref<LayoutValues | null>(null)
const pendingResets = ref<Set<Field>>(new Set())

// Loaded values for dirty tracking.
const original = ref<LayoutValues | null>(null)
const { saving, saveStatus, error: saveError, save: doSave } = useSaveState()

function fieldValue(f: Field): number | boolean | string {
  return refByField[f].value
}

const isDirty = computed(() => {
  if (!original.value) return false
  if (pendingResets.value.size > 0) return true
  return FIELDS.some(f => fieldValue(f) !== original.value![f])
})

function applyState(st: LayoutState) {
  maxWidth.value = st.values.max_width
  stickyNav.value = st.values.sticky_nav
  gridMinWidth.value = st.values.grid_min_width
  gridMaxColumns.value = st.values.grid_max_columns
  postFollowsPage.value = st.values.post_follows_page
  postWidth.value = st.values.post_width
  toc.value = st.values.toc
  showTags.value = st.values.show_tags
  showDate.value = st.values.show_date
  sources.value = st.sources
  inherited.value = st.inherited
  original.value = { ...st.values }
  pendingResets.value = new Set()
  invalidFields.value = new Set()
  draftVersion.value++
}

const loadError = ref('')
const { loading } = usePageLoad(async () => {
  applyState(await getLayout())
}, loadError)

// ── Cascade chips ────────────────────────────────────────────────────────────
function fmtVal(v: number | boolean | string): string {
  if (typeof v === 'boolean') return v ? t('pages.layoutPage.valOn') : t('pages.layoutPage.valOff')
  return String(v)
}
function chipLabel(f: Field): string {
  if (pendingResets.value.has(f)) return t('pages.layoutPage.chipWillInherit', { val: fmtVal(inherited.value?.[f] ?? '') })
  if (original.value && fieldValue(f) !== original.value[f]) return t('pages.layoutPage.unsaved')
  const s = sources.value[f]
  if (s === 'instance') return t('pages.layoutPage.chipOverridden')
  if (s === 'theme') return t('pages.layoutPage.chipTheme', { val: fmtVal(inherited.value?.[f] ?? '') })
  return t('pages.layoutPage.chipDefault')
}
function isOverridden(f: Field): boolean {
  return !pendingResets.value.has(f) && sources.value[f] === 'instance'
}
function resetField(f: Field) {
  if (!inherited.value) return
  pendingResets.value.add(f)
  ;(refByField[f] as Ref<unknown>).value = inherited.value[f]
  _onValidity(f, true)
  fieldDraftVersions.value[f] = (fieldDraftVersions.value[f] ?? 0) + 1
  pendingResets.value = new Set(pendingResets.value)
}

const fixtureRef = ref<InstanceType<typeof FixturePreview> | null>(null)

function syncLayoutPreview() {
  try {
    const doc = fixtureRef.value?.previewRef?.contentDocument
    if (!doc) return
    doc.documentElement.style.setProperty('--max-width', `${maxWidth.value}rem`)
    doc.documentElement.style.setProperty('--grid-min-width', `${gridMinWidth.value}rem`)
    doc.documentElement.style.setProperty('--post-width', postFollowsPage.value ? '100%' : `${postWidth.value}rem`)
    // Sticky nav — target the header (the nav's parent), matching the builder:
    // sticky on .site-nav has zero travel inside its own-height parent.
    let style = doc.getElementById('sakka-sticky-nav')
    if (stickyNav.value) {
      if (!style) {
        style = doc.createElement('style')
        style.id = 'sakka-sticky-nav'
        doc.head.appendChild(style)
      }
      style.textContent = '.site-header { position: sticky; top: 0; z-index: 100; background: var(--bg); }'
    } else if (style) {
      style.remove()
    }
    // Metadata + TOC toggles — mirror the builder's hide rules live, so the
    // preview responds immediately instead of only after Save + rebuild.
    let toggles = doc.getElementById('sakka-layout-toggles')
    if (!toggles) {
      toggles = doc.createElement('style')
      toggles.id = 'sakka-layout-toggles'
      doc.head.appendChild(toggles)
    }
    const rules: string[] = ['.post-body { max-width: var(--post-width); }']
    // Explicitly restore Automatic too: the loaded built stylesheet may
    // contain the previously saved cap until the next build completes.
    const columnFloor = gridMaxColumns.value > 0
      ? `calc((100% - ${gridMaxColumns.value - 1} * var(--grid-gap, 1rem)) / ${gridMaxColumns.value})` : '0px'
    rules.push(`.space-grid:not(.space-grid--minimal):not([data-layout]), .space-grid:not(.space-grid--minimal)[data-layout="cards"] { grid-template-columns: repeat(auto-fill, minmax(min(100%, max(var(--grid-min-width, 16rem), ${columnFloor})), 1fr)); }`)
    if (!showTags.value) rules.push('.post-header .tags { display: none !important; }')
    if (!showDate.value) rules.push('.post-header .post-meta time { display: none !important; }')
    if (toc.value === 'none') rules.push('.toc-float { display: none !important; }')
    toggles.textContent = rules.join('\n')
    setHighlight(highlightTarget.value)
    measurePreview()
  } catch { /* iframe not ready */ }
}

watch([maxWidth, stickyNav, gridMinWidth, gridMaxColumns, postFollowsPage, postWidth, toc, showTags, showDate], () => {
  // Editing a field after marking it for reset turns it back into an override.
  if (inherited.value) {
    let changed = false
    for (const f of pendingResets.value) {
      if (fieldValue(f) !== inherited.value[f]) {
        pendingResets.value.delete(f)
        changed = true
      }
    }
    if (changed) pendingResets.value = new Set(pendingResets.value)
  }
  syncLayoutPreview()
})

function resetAll() {
  if (!original.value) return
  maxWidth.value = original.value.max_width
  stickyNav.value = original.value.sticky_nav
  gridMinWidth.value = original.value.grid_min_width
  gridMaxColumns.value = original.value.grid_max_columns
  postFollowsPage.value = original.value.post_follows_page
  postWidth.value = original.value.post_width
  toc.value = original.value.toc
  showTags.value = original.value.show_tags
  showDate.value = original.value.show_date
  pendingResets.value = new Set()
  invalidFields.value = new Set()
  draftVersion.value++
}

function save() {
  if (invalidFields.value.size || saving.value || !isDirty.value) return
  doSave(async () => {
    building.value = true
    try {
      const patch: LayoutPatch = {}
      const resets: string[] = []
      for (const f of FIELDS) {
        if (pendingResets.value.has(f)) {
          resets.push(f)
        } else if (original.value && fieldValue(f) !== original.value[f]) {
          ;(patch as Record<string, unknown>)[f] = fieldValue(f)
        }
      }
      if (resets.length) patch.reset = resets
      const st = await updateLayout(patch)
      applyState(st)
      await triggerBuild()
      fixtureRef.value?.renderPreview()
    } finally {
      building.value = false
    }
  })
}

// Preview measurements use the theme's root font size, not the admin font.
function measurePreview() {
  const win = fixtureRef.value?.previewRef?.contentWindow
  if (!win) return
  win.requestAnimationFrame(() => {
    const root = win.document.documentElement
    rootRem.value = parseFloat(win.getComputedStyle(root).fontSize) || 16
    previewOverflow.value = Math.max(0, root.scrollWidth - root.clientWidth)
    const grid = win.document.querySelector('.space-grid:not(.space-grid--minimal):not([data-layout]), .space-grid:not(.space-grid--minimal)[data-layout="cards"]')
    const tracks = grid ? win.getComputedStyle(grid).gridTemplateColumns : ''
    previewColumns.value = tracks && tracks !== 'none' ? tracks.split(' ').length : null
  })
}

const highlightTarget = ref<string | null>('max-width')
watch(showGuides, () => setHighlight(highlightTarget.value))
// --- Preview highlight ---
const HIGHLIGHT_SELECTORS: Record<string, string> = {
  'max-width': '.content-wrap',
  'sticky-nav': '.site-header',
  'grid-min-width': '.space-grid',
  'post-width': '.post-body',
  'toc': '.toc-float',
}

function setHighlight(setting: string | null) {
  if (setting) highlightTarget.value = setting
  try {
    const doc = fixtureRef.value?.previewRef?.contentDocument
    if (!doc) return
    doc.querySelectorAll('[data-sakka-hl]').forEach(el => {
      el.removeAttribute('data-sakka-hl')
    })
    let style = doc.getElementById('sakka-hl-style')
    if (!style) {
      style = doc.createElement('style')
      style.id = 'sakka-hl-style'
      doc.head.appendChild(style)
    }
    style.textContent = showGuides.value ? `
      body { background-color: color-mix(in srgb, var(--bg, white) 88%, var(--fg, black) 12%) !important; }
      .content-wrap { background-color: var(--bg, white); box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--fg, black) 25%, transparent); }
      .post-body { background-color: color-mix(in srgb, #527fc3 15%, var(--bg, white)); box-shadow: inset 0 0 0 1px #527fc3; }
      [data-sakka-hl] { outline: 2px dashed #527fc3 !important; outline-offset: 4px !important; }
    ` : ''
    if (showGuides.value && setting && HIGHLIGHT_SELECTORS[setting]) {
      doc.querySelectorAll(HIGHLIGHT_SELECTORS[setting]).forEach(el => {
        el.setAttribute('data-sakka-hl', '')
      })
    }
  } catch {
    // cross-origin
  }
}
</script>

<template>
  <!-- Loading -->
  <template v-if="loading">
    <div class="px-8 py-5 bg-admin-surface border-b border-admin-border shrink-0">
      <h1 class="text-xl font-semibold text-admin-fg">{{ t('pages.layoutPage.loading') }}</h1>
    </div>
    <div class="flex-1 flex items-center justify-center">
      <span class="text-sm text-admin-muted">{{ t('pages.layoutPage.loadingSettings') }}</span>
    </div>
  </template>

  <template v-else>
    <!-- Error banners -->
    <div v-if="loadError" class="px-6 py-2 bg-red-50 text-red-700 text-sm border-b border-red-200 shrink-0">
      {{ loadError }}
    </div>
    <div v-if="saveError" class="px-6 py-2 bg-red-50 text-red-700 text-sm border-b border-red-200 flex items-center gap-2 shrink-0">
      {{ saveError }}
      <button class="ml-auto text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer text-xs" @click="saveError = ''">{{ t('pages.layoutPage.dismiss') }}</button>
    </div>

    <UiEditor
      ref="editorRef"
      :save-disabled="invalidFields.size > 0"
      :groups="groups"
      v-model:activeGroup="activeGroup"
      :is-dirty="isDirty || invalidFields.size > 0"
      :saving="saving"
      :save-status="saveStatus"
      :building="building"
      hide-filter
      config-placement="top"
      @save="save"
      @reset="resetAll"
      @refresh-preview="fixtureRef?.renderPreview()"
    >
      <template #toolbar-start>
        <EditorToolbarNav :back-label="t('pages.layoutPage.backLabel')" back-to="/admin/settings/appearance" :title="t('pages.layoutPage.title')" />
      </template>

      <template #preview>
        <div class="preview-tools">
          <label class="guide-toggle"><input v-model="showGuides" type="checkbox">{{ t('pages.layoutPage.guides') }}</label>
          <div v-if="showGuides" class="region-legend" :aria-label="t('pages.layoutPage.previewOnly')">
            <span class="region-screen">{{ t('pages.layoutPage.screenRegion') }}</span>
            <span class="region-page">{{ t('pages.layoutPage.pageGroup') }}</span>
            <span v-if="section === 'page'" class="region-body">{{ t('pages.layoutPage.readingGroup') }}</span>
          </div>
          <span v-if="section === 'cards' && previewColumns !== null" class="preview-grid-status" role="status">
            {{ t('pages.layoutPage.previewColumns', { count: previewColumns }) }}
          </span>
        </div>
        <div v-if="previewOverflow > 1" class="overflow-notice" role="status">{{ t('pages.layoutPage.overflow', { px: previewOverflow }) }}</div>
        <FixturePreview ref="fixtureRef" v-model:tab="previewTab" theme="vanilla-base" :allowed-tabs="['home', 'blog', 'wiki', 'space', 'cards']" viewport-controls class="flex-1" @loaded="syncLayoutPreview" @viewport-resize="measurePreview" />
      </template>

      <template #config>
        <div class="layout-config">
          <div class="layout-sections" role="group" :aria-label="t('pages.layoutPage.layoutSection')">
            <button type="button" :aria-pressed="section === 'page'" @click="_handleSection('page')">{{ t('pages.layoutPage.pageGroup') }}</button>
            <button type="button" :aria-pressed="section === 'cards'" @click="_handleSection('cards')">{{ t('pages.layoutPage.cardsSection') }}</button>
          </div>
          <p v-if="invalidFields.size" role="alert" class="draft-error">{{ t('pages.layoutPage.invalidWidths') }}</p>
          <div class="sizing-controls" :class="{ 'separate-body': section === 'page' && !postFollowsPage }">
            <section v-show="section === 'cards'" class="card-controls" @focusin="setHighlight('grid-min-width')" @mouseenter="setHighlight('grid-min-width')">
              <fieldset class="column-choices" aria-describedby="column-help">
                <legend>{{ t('pages.layoutPage.maximumColumns') }}</legend>
                <div class="column-segments">
                  <label v-for="count in [0, 1, 2, 3, 4, 5, 6]" :key="count">
                    <input v-model="gridMaxColumns" type="radio" name="grid-max-columns" :value="count" :aria-label="count ? String(count) : t('pages.layoutPage.automatic')">
                    <span>{{ count || t('pages.layoutPage.autoShort') }}</span>
                  </label>
                </div>
              </fieldset>
              <div class="width-meta">
                <span id="column-help">{{ t('pages.layoutPage.fewerColumns') }}</span>
                <span class="field-source">{{ chipLabel('grid_max_columns') }}</span>
                <button v-if="isOverridden('grid_max_columns')" type="button" class="src-reset" @click="resetField('grid_max_columns')">{{ t('pages.layoutPage.reset') }}</button>
              </div>
              <button type="button" data-testid="card-details" class="details-toggle" :aria-expanded="cardDetailsOpen" aria-controls="card-width-details" @click="cardDetailsOpen = !cardDetailsOpen">
                <span>{{ t('pages.layoutPage.cardWidth') }}</span>
                <span v-if="!cardDetailsOpen" class="details-value">{{ t('pages.layoutPage.minimumSummary', { width: gridMinWidth }) }}</span>
                <span class="disclosure-chevron" :class="{ expanded: cardDetailsOpen }" aria-hidden="true"></span>
              </button>
            </section>
            <section v-for="control in widthControls" :key="control.field" class="width-control" :class="{ 'body-width-control': control.field === 'post_width' }" v-show="controlVisible(control.field)" :id="control.field === 'grid_min_width' ? 'card-width-details' : undefined"
              @mouseenter="setHighlight(control.target)" @focusin="setHighlight(control.target)">
              <RangeSlider :key="`${control.field}-${draftVersion}-${fieldDraftVersions[control.field] ?? 0}`"
                :model-value="Number(fieldValue(control.field))"
                :label="t(`pages.layoutPage.${control.label}`)"
                :aria-label="t(`pages.layoutPage.${control.label}`)"
                unit="rem" :min="control.min" :max="control.max"
                @update:model-value="_handleWidth(control.field, $event)"
                @validity-change="_onValidity(control.field, $event)" />
              <div class="width-meta">
                <span :title="t('pages.layoutPage.widthEquivalent', { px: Math.round(Number(fieldValue(control.field)) * rootRem), base: rootRem })">{{ t('pages.layoutPage.widthPixels', { px: Math.round(Number(fieldValue(control.field)) * rootRem) }) }}</span>
                <span class="field-source">{{ chipLabel(control.field) }}</span>
                <button v-if="isOverridden(control.field)" type="button" class="src-reset" @click="resetField(control.field)">{{ t('pages.layoutPage.reset') }}</button>
              </div>
              <div v-if="control.field === 'max_width'" class="body-link">
                <label><input type="checkbox" :checked="postFollowsPage" :aria-label="t('pages.layoutPage.bodyFollowsPage')" @change="_handleFollowsPage">{{ t('pages.layoutPage.bodyFollowsPage') }}</label>
                <span class="field-source">{{ chipLabel('post_follows_page') }}</span>
                <button v-if="isOverridden('post_follows_page')" type="button" class="src-reset" @click="resetField('post_follows_page')">{{ t('pages.layoutPage.reset') }}</button>
              </div>
              <p v-if="control.field === 'post_width' && postWidth * rootRem > maxWidth * rootRem - 2 * rootRem" class="width-hint">{{ t('pages.layoutPage.pageLimitsReading') }}</p>
            </section>
            <p class="sizing-note">{{ t(section === 'page' ? 'pages.layoutPage.fluidWidthHint' : 'pages.layoutPage.spaceCardsOnly') }}</p>
          </div>
          <DisclosureSection v-show="section === 'page'" v-model:open="behaviorOpen" :title="t('pages.layoutPage.behavior')" flush size="sm">
            <div class="behavior-controls">
          <div class="config-field" @mouseenter="setHighlight('sticky-nav')" @mouseleave="setHighlight(null)">
            <div class="toggle-field">
              <ToggleSwitch v-model="stickyNav" :aria-label="t('pages.layoutPage.stickyNav')" />
              <span class="toggle-label">{{ t('pages.layoutPage.stickyNav') }}</span>
              <span class="src-chip" :class="isOverridden('sticky_nav') ? 'src-over' : 'src-inherit'">{{ chipLabel('sticky_nav') }}</span>
              <button v-if="isOverridden('sticky_nav')" class="src-reset" @click="resetField('sticky_nav')">{{ t('pages.layoutPage.reset') }}</button>
            </div>
          </div>
          <div class="config-field" @mouseenter="setHighlight('toc')" @mouseleave="setHighlight(null)">
            <div class="field-head">
              <label class="field-label">{{ t('pages.layoutPage.tableOfContents') }}</label>
              <span class="src-chip" :class="isOverridden('toc') ? 'src-over' : 'src-inherit'">{{ chipLabel('toc') }}</span>
              <button v-if="isOverridden('toc')" class="src-reset" @click="resetField('toc')">{{ t('pages.layoutPage.reset') }}</button>
            </div>
            <select v-model="toc" class="field-select">
              <option value="floating">{{ t('pages.layoutPage.tocFloating') }}</option>
              <option value="none">{{ t('pages.layoutPage.tocHidden') }}</option>
            </select>
          </div>
          <div class="config-field">
            <label class="field-label">{{ t('pages.layoutPage.postMetadata') }}</label>
            <div class="toggle-field">
              <ToggleSwitch v-model="showTags" :aria-label="t('pages.layoutPage.showTags')" />
              <span class="toggle-label">{{ t('pages.layoutPage.showTags') }}</span>
              <span class="src-chip" :class="isOverridden('show_tags') ? 'src-over' : 'src-inherit'">{{ chipLabel('show_tags') }}</span>
              <button v-if="isOverridden('show_tags')" class="src-reset" @click="resetField('show_tags')">{{ t('pages.layoutPage.reset') }}</button>
            </div>
            <div class="toggle-field">
              <ToggleSwitch v-model="showDate" :aria-label="t('pages.layoutPage.showDate')" />
              <span class="toggle-label">{{ t('pages.layoutPage.showDate') }}</span>
              <span class="src-chip" :class="isOverridden('show_date') ? 'src-over' : 'src-inherit'">{{ chipLabel('show_date') }}</span>
              <button v-if="isOverridden('show_date')" class="src-reset" @click="resetField('show_date')">{{ t('pages.layoutPage.reset') }}</button>
            </div>
            <!-- No author toggle: the public theme renders no author anywhere
                 (authorship never reaches the static build), so the control was
                 a no-op. The backend setting stays for when author display
                 ships as a real feature. -->
          </div>
            </div>
          </DisclosureSection>
        </div>
      </template>


    </UiEditor>
  </template>
</template>

<style scoped>
.layout-config { container-type: inline-size; width: 100%; max-width: 44rem; margin-inline: auto; display: flex; flex-direction: column; gap: .75rem; }
.layout-sections { display: flex; gap: 1.5rem; border-bottom: 1px solid var(--admin-border); }
.layout-sections button { position: relative; min-height: 40px; padding: .5rem .125rem .75rem; border: 0; background: transparent; color: var(--admin-muted); cursor: pointer; font: inherit; font-size: .875rem; font-weight: 600; }
.layout-sections button[aria-pressed="true"] { color: var(--admin-fg); }
.layout-sections button[aria-pressed="true"]::after { content: ''; position: absolute; bottom: -1px; height: 2px; left: 0; right: 0; background: var(--admin-accent); }
.layout-sections button:hover { color: var(--admin-fg); }
.sizing-controls { min-width: 0; padding: .375rem 0 0; }
.width-control { display: flex; flex-direction: column; gap: .25rem; min-width: 0; }
.body-width-control { padding-top: .75rem; }
.width-meta { display: flex; flex-wrap: wrap; align-items: center; gap: .5rem; color: var(--admin-muted); font-size: .75rem; min-height: 24px; font-variant-numeric: tabular-nums; }
.field-source, .src-chip { margin-left: auto; color: var(--admin-muted); font-size: .75rem; font-weight: 400; }
.src-reset { min-height: 28px; padding: .125rem .25rem; border: 0; background: transparent; color: var(--admin-accent); cursor: pointer; font: inherit; font-size: .75rem; text-decoration: underline; text-underline-offset: 3px; }
.body-link { display: flex; flex-wrap: wrap; align-items: center; gap: .5rem; margin-top: .75rem; padding-top: .5rem; border-top: 1px solid var(--admin-border); }
.body-link label, .guide-toggle { display: inline-flex; align-items: center; gap: .5rem; min-height: 32px; cursor: pointer; }
.body-link label { font-size: .8125rem; color: var(--admin-fg); }
.body-link input, .guide-toggle input { appearance: none; display: grid; place-content: center; border: 1px solid var(--admin-muted); border-radius: 4px; background: var(--admin-bg); width: 16px; height: 16px; margin: 0; accent-color: var(--admin-accent); flex-shrink: 0; }
.body-link input:checked, .guide-toggle input:checked { background: var(--admin-accent); border-color: var(--admin-accent); }
.body-link input:checked::after, .guide-toggle input:checked::after { content: ''; width: 7px; height: 4px; border-left: 2px solid var(--admin-accent-fg); border-bottom: 2px solid var(--admin-accent-fg); transform: translateY(-1px) rotate(-45deg); }
.card-controls { display: flex; flex-direction: column; gap: .5rem; }
.column-choices { min-width: 0; border: 0; margin: 0; padding: 0; }
.column-choices legend { padding: 0; margin-bottom: .75rem; font-size: .875rem; font-weight: 600; color: var(--admin-fg); }
.column-segments { display: grid; grid-template-columns: minmax(3rem, 1.5fr) repeat(6, minmax(24px, 1fr)); padding: 3px; gap: 2px; border: 1px solid var(--admin-border); border-radius: 8px; background: var(--admin-bg); }
.column-segments label { position: relative; min-width: 0; cursor: pointer; }
.column-segments input { position: absolute; inset: 0; width: 100%; height: 100%; margin: 0; opacity: 0; cursor: pointer; }
.column-segments span { display: flex; align-items: center; justify-content: center; min-height: 36px; border-radius: 5px; color: var(--admin-muted); font-size: .875rem; font-weight: 500; font-variant-numeric: tabular-nums; }
.column-segments input:checked + span { background: var(--admin-accent); color: var(--admin-accent-fg); }
.column-segments input:hover:not(:checked) + span { background: var(--admin-surface); color: var(--admin-fg); }
.column-segments input:focus-visible + span { outline: 2px solid var(--admin-fg); outline-offset: -2px; }
.details-toggle { display: flex; gap: .75rem; align-items: center; width: 100%; min-height: 44px; margin-top: .375rem; padding: .625rem 0; border: 0; border-top: 1px solid var(--admin-border); background: transparent; color: var(--admin-fg); cursor: pointer; text-align: left; font: inherit; font-size: .8125rem; }
.details-value { margin-left: auto; color: var(--admin-muted); font-size: .75rem; font-variant-numeric: tabular-nums; }
.disclosure-chevron { width: 6px; height: 6px; flex-shrink: 0; border-right: 1.5px solid currentColor; border-bottom: 1.5px solid currentColor; transform: rotate(-45deg); margin: 0 .25rem 0 auto; }
.details-value + .disclosure-chevron { margin-left: 0; }
.disclosure-chevron.expanded { transform: rotate(45deg); }
.width-hint, .sizing-note { margin: 0; color: var(--admin-muted); font-size: .75rem; line-height: 1.5; }
.sizing-note { margin-top: .75rem; }
.layout-config :deep(.rs-header) { flex-wrap: wrap; gap: .5rem; }
.layout-config :deep(.rs-label) { font-size: .875rem; text-transform: none; letter-spacing: normal; }
.layout-config :deep(.rs-number) { min-height: 36px; width: 4rem; font-size: 1rem; font-weight: 500; border-radius: 6px; }
.layout-config :deep(.rs-unit) { font-size: .75rem; margin-left: .25rem; }
.layout-config :deep(.rs-track-wrap) { height: 28px; }
.layout-config :deep(.rs-slider:focus-visible) { outline: 2px solid var(--admin-accent); outline-offset: 5px; }
.preview-tools { display: flex; flex-wrap: wrap; align-items: center; gap: .25rem 1.25rem; padding: .25rem .875rem; border-bottom: 1px solid var(--admin-border); background: var(--admin-surface); color: var(--admin-muted); font-size: .75rem; }
.region-legend { display: flex; flex-wrap: wrap; gap: .75rem; }
.region-legend span { display: inline-flex; align-items: center; gap: .3rem; }
.region-legend span::before { content: ''; display: block; width: .625rem; height: .625rem; border: 1px solid var(--admin-muted); border-radius: 2px; }
.region-screen::before { background: #858a94; }
.region-page::before { background: #fff; } /* theme-token-allow: legend matches the white page guide inside the preview */
.region-body::before { background: #b8d0f1; }
.preview-grid-status { margin-left: auto; font-variant-numeric: tabular-nums; }
.overflow-notice { padding: .375rem .875rem; color: var(--admin-warning, #b45309); background: var(--admin-surface); font-size: .75rem; }
.behavior-controls { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 16rem), 1fr)); align-items: start; gap: 1rem; }
.config-field { display: flex; flex-direction: column; gap: .5rem; }
.field-head, .toggle-field { display: flex; flex-wrap: wrap; align-items: center; gap: .5rem; }
.field-label, .toggle-label { color: var(--admin-fg); font-size: .8125rem; }
.field-select { font-size: .8125rem; min-height: 36px; padding: .375rem .5rem; border: 1px solid var(--admin-border); border-radius: 6px; background: var(--admin-surface); color: var(--admin-fg); }
.draft-error { color: var(--admin-fg); font-size: .8125rem; margin: 0; }
button:focus-visible, input[type="checkbox"]:focus-visible, .field-select:focus-visible { outline: 2px solid var(--admin-accent); outline-offset: 3px; }
/* Keep the preview tall when both widths are visible on a wide editor. */
@container (min-width: 40rem) {
  .separate-body { display: grid; grid-template-columns: 1fr 1fr; column-gap: 2rem; align-items: start; }
  .separate-body .body-width-control { padding-top: 0; }
  .separate-body .sizing-note { grid-column: 1 / -1; }
}
@media (max-width: 380px) {
  .column-segments { padding: 2px; gap: 0; }
  .body-link .field-source { margin-left: 1.5rem; }
}
</style>
