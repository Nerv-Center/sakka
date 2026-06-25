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
import CssUnitInput from '@/components/ui/CssUnitInput.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'

const { t } = useI18n()

const groups = computed<UiEditorGroup[]>(() => [
  { key: 'site', label: t('pages.layoutPage.groupSiteWide'), icon: 'i-carbon-fit-to-width' },
  { key: 'posts', label: t('pages.layoutPage.groupPosts'), icon: 'i-carbon-document' },
])
const activeGroup = ref('site')

const building = ref(false)

// Site-wide
const maxWidth = ref(48)
const stickyNav = ref(false)
const gridMinWidth = ref(16)
// Posts
const postWidth = ref(42)
const toc = ref('floating')
const showTags = ref(true)
const showDate = ref(true)

// The cascade: where each value comes from + what reset restores.
const FIELDS = [
  'max_width', 'sticky_nav', 'grid_min_width',
  'post_width', 'toc', 'show_tags', 'show_date',
] as const
type Field = (typeof FIELDS)[number]
const refByField: Record<Field, Ref<number> | Ref<boolean> | Ref<string>> = {
  max_width: maxWidth, sticky_nav: stickyNav, grid_min_width: gridMinWidth,
  post_width: postWidth, toc, show_tags: showTags, show_date: showDate,
}
const sources = ref<Record<Field, LayoutSource>>({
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

// Reading width renders inside the content container, so anything past
// Content Max Width is geometrically unreachable. Cap the slider there
// (the API also hard-caps post_width at 80) so its endpoint is the real
// achievable maximum instead of a dead zone.
const postWidthMax = computed(() => Math.min(80, maxWidth.value))

function applyState(st: LayoutState) {
  maxWidth.value = st.values.max_width
  stickyNav.value = st.values.sticky_nav
  gridMinWidth.value = st.values.grid_min_width
  postWidth.value = st.values.post_width
  toc.value = st.values.toc
  showTags.value = st.values.show_tags
  showDate.value = st.values.show_date
  sources.value = st.sources
  inherited.value = st.inherited
  original.value = { ...st.values }
  pendingResets.value = new Set()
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
  pendingResets.value = new Set(pendingResets.value)
}

const fixtureRef = ref<InstanceType<typeof FixturePreview> | null>(null)

function syncLayoutPreview() {
  try {
    const doc = fixtureRef.value?.previewRef?.contentDocument
    if (!doc) return
    doc.documentElement.style.setProperty('--max-width', `${maxWidth.value}rem`)
    doc.documentElement.style.setProperty('--grid-min-width', `${gridMinWidth.value}rem`)
    doc.documentElement.style.setProperty('--post-width', `${postWidth.value}rem`)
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
    const rules: string[] = []
    if (!showTags.value) rules.push('.post-header .tags { display: none !important; }')
    if (!showDate.value) rules.push('.post-header .post-meta time { display: none !important; }')
    if (toc.value === 'none') rules.push('.toc-float { display: none !important; }')
    toggles.textContent = rules.join('\n')
  } catch { /* iframe not ready */ }
}

watch([maxWidth, stickyNav, gridMinWidth, postWidth, toc, showTags, showDate], () => {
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
  postWidth.value = original.value.post_width
  toc.value = original.value.toc
  showTags.value = original.value.show_tags
  showDate.value = original.value.show_date
  pendingResets.value = new Set()
}

function save() {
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

// --- Preview highlight ---
const HIGHLIGHT_SELECTORS: Record<string, string> = {
  'max-width': '.site-nav, main, footer',
  'sticky-nav': '.site-nav',
  'grid-min-width': '.space-grid',
  'post-width': '.post-body',
  'toc': '.toc-float',
}

function setHighlight(setting: string | null) {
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
      style.textContent = '[data-sakka-hl] { outline: 2px dashed rgba(99, 102, 241, 0.5) !important; outline-offset: -2px !important; }'
      doc.head.appendChild(style)
    }
    if (setting && HIGHLIGHT_SELECTORS[setting]) {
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
      :groups="groups"
      v-model:activeGroup="activeGroup"
      :is-dirty="isDirty"
      :saving="saving"
      :save-status="saveStatus"
      :building="building"
      hide-filter
      @save="save"
      @reset="resetAll"
      @refresh-preview="fixtureRef?.renderPreview()"
    >
      <template #toolbar-start>
        <EditorToolbarNav :back-label="t('pages.layoutPage.backLabel')" back-to="/themes" :title="t('pages.layoutPage.title')" />
      </template>

      <template #preview>
        <FixturePreview ref="fixtureRef" theme="vanilla-base" class="flex-1" @loaded="syncLayoutPreview" />
      </template>

      <template #config>
        <!-- Site-wide tab -->
        <div v-if="activeGroup === 'site'" class="layout-config">
          <div class="config-field" @mouseenter="setHighlight('sticky-nav')" @mouseleave="setHighlight(null)">
            <div class="toggle-field">
              <ToggleSwitch v-model="stickyNav" />
              <span class="toggle-label">{{ t('pages.layoutPage.stickyNav') }}</span>
              <span class="src-chip" :class="isOverridden('sticky_nav') ? 'src-over' : 'src-inherit'">{{ chipLabel('sticky_nav') }}</span>
              <button v-if="isOverridden('sticky_nav')" class="src-reset" @click="resetField('sticky_nav')">{{ t('pages.layoutPage.reset') }}</button>
            </div>
          </div>
        </div>

        <!-- Posts tab -->
        <div v-if="activeGroup === 'posts'" class="layout-config">
          <div class="config-field" @mouseenter="setHighlight('post-width')" @mouseleave="setHighlight(null)">
            <div class="field-head">
              <span class="src-chip" :class="isOverridden('post_width') ? 'src-over' : 'src-inherit'">{{ chipLabel('post_width') }}</span>
              <button v-if="isOverridden('post_width')" class="src-reset" @click="resetField('post_width')">{{ t('pages.layoutPage.reset') }}</button>
            </div>
            <RangeSlider
              v-model="postWidth"
              :min="20" :max="postWidthMax"
              :label="t('pages.layoutPage.readingWidth')"
              unit="rem"
              :default-value="42"
            />
            <p v-if="maxWidth < 80" class="field-hint">
              {{ t('pages.layoutPage.cappedByMaxWidth', { n: maxWidth }) }}
            </p>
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
              <ToggleSwitch v-model="showTags" />
              <span class="toggle-label">{{ t('pages.layoutPage.showTags') }}</span>
              <span class="src-chip" :class="isOverridden('show_tags') ? 'src-over' : 'src-inherit'">{{ chipLabel('show_tags') }}</span>
              <button v-if="isOverridden('show_tags')" class="src-reset" @click="resetField('show_tags')">{{ t('pages.layoutPage.reset') }}</button>
            </div>
            <div class="toggle-field">
              <ToggleSwitch v-model="showDate" />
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
      </template>

      <template #bottom-panel>
        <div class="bottom-controls">
          <div @mouseenter="setHighlight('max-width')" @mouseleave="setHighlight(null)">
            <div class="field-head">
              <span class="src-chip" :class="isOverridden('max_width') ? 'src-over' : 'src-inherit'">{{ chipLabel('max_width') }}</span>
              <button v-if="isOverridden('max_width')" class="src-reset" @click="resetField('max_width')">{{ t('pages.layoutPage.reset') }}</button>
            </div>
            <CssUnitInput
              v-model="maxWidth"
              :label="t('pages.layoutPage.contentMaxWidth')"
              unit="rem"
              :min="30"
              :max="120"
            />
          </div>
          <div @mouseenter="setHighlight('grid-min-width')" @mouseleave="setHighlight(null)">
            <div class="field-head">
              <span class="src-chip" :class="isOverridden('grid_min_width') ? 'src-over' : 'src-inherit'">{{ chipLabel('grid_min_width') }}</span>
              <button v-if="isOverridden('grid_min_width')" class="src-reset" @click="resetField('grid_min_width')">{{ t('pages.layoutPage.reset') }}</button>
            </div>
            <CssUnitInput
              v-model="gridMinWidth"
              :label="t('pages.layoutPage.cardGridDensity')"
              unit="rem"
              :min="10"
              :max="28"
            />
          </div>
        </div>
      </template>
    </UiEditor>
  </template>
</template>

<style scoped>
.layout-config {
  display: flex;
  flex-direction: column;
  gap: 1rem;
}

.config-field {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.field-head {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}

.field-label {
  font-size: 0.65rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--admin-fg);
}

.field-select {
  font-size: 0.8rem;
  padding: 0.35rem 0.5rem;
  border: 1px solid var(--admin-border);
  border-radius: 6px;
  background: var(--admin-surface);
  color: var(--admin-fg);
  outline: none;
}
.field-select:focus { border-color: var(--admin-accent); }

.field-hint {
  margin: 0;
  font-size: 0.65rem;
  color: var(--admin-muted);
}

.toggle-field {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}

.toggle-label {
  font-size: 0.8rem;
  color: var(--admin-fg);
}

/* ── Cascade chips ── */
.src-chip {
  font-size: 0.6rem;
  font-weight: 700;
  padding: 1px 7px;
  border-radius: 999px;
  margin-left: auto;
  white-space: nowrap;
}
.src-inherit { background: #e8f3ec; color: #2e7d4f; }
.src-over { background: #fdf3d8; color: #9a6700; }
.src-reset {
  font-size: 0.65rem;
  color: #b4540a;
  background: none;
  border: 1px solid currentColor;
  border-radius: 6px;
  padding: 1px 7px;
  cursor: pointer;
  white-space: nowrap;
}

/* ── Bottom panel controls ── */
.bottom-controls {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 1.5rem;
  padding: 0.75rem 1rem;
}
</style>
