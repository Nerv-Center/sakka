<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import EditorToolbarNav from '@/components/ui/EditorToolbarNav.vue'
import { getLayout, updateLayout, triggerBuild } from '@/api/client'
import type { LayoutConfig } from '@/api/client'
import { useSaveState } from '@/composables/useSaveState'
import { usePageLoad } from '@/composables/usePageLoad'
import UiEditor from '@/components/ui/UiEditor.vue'
import type { UiEditorGroup } from '@/components/ui/UiEditor.vue'
import FixturePreview from '@/components/ui/FixturePreview.vue'
import CssUnitInput from '@/components/ui/CssUnitInput.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'

const groups: UiEditorGroup[] = [
  { key: 'site', label: 'Site-wide', icon: 'i-carbon-fit-to-width' },
  { key: 'posts', label: 'Posts', icon: 'i-carbon-document' },
]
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
const showAuthor = ref(true)

// Originals for dirty tracking
const original = ref<LayoutConfig | null>(null)
const { saving, saveStatus, error: saveError, save: doSave } = useSaveState()

const isDirty = computed(() => {
  if (!original.value) return false
  return maxWidth.value !== original.value.max_width
    || stickyNav.value !== original.value.sticky_nav
    || gridMinWidth.value !== original.value.grid_min_width
    || postWidth.value !== original.value.post_width
    || toc.value !== original.value.toc
    || showTags.value !== original.value.show_tags
    || showDate.value !== original.value.show_date
    || showAuthor.value !== original.value.show_author
})

const loadError = ref('')
const { loading } = usePageLoad(async () => {
  const data = await getLayout()
  maxWidth.value = data.max_width
  stickyNav.value = data.sticky_nav
  gridMinWidth.value = data.grid_min_width
  postWidth.value = data.post_width
  toc.value = data.toc
  showTags.value = data.show_tags
  showDate.value = data.show_date
  showAuthor.value = data.show_author
  original.value = { ...data }
}, loadError)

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

watch([maxWidth, stickyNav, gridMinWidth, postWidth, toc, showTags, showDate, showAuthor], () => syncLayoutPreview())

function resetAll() {
  if (!original.value) return
  maxWidth.value = original.value.max_width
  stickyNav.value = original.value.sticky_nav
  gridMinWidth.value = original.value.grid_min_width
  postWidth.value = original.value.post_width
  toc.value = original.value.toc
  showTags.value = original.value.show_tags
  showDate.value = original.value.show_date
  showAuthor.value = original.value.show_author
}

function save() {
  doSave(async () => {
    building.value = true
    try {
      const data = await updateLayout({
        max_width: maxWidth.value,
        sticky_nav: stickyNav.value,
        grid_min_width: gridMinWidth.value,
        post_width: postWidth.value,
        toc: toc.value,
        show_tags: showTags.value,
        show_date: showDate.value,
        show_author: showAuthor.value,
      })
      original.value = { ...data }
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
      <h1 class="text-xl font-semibold text-admin-fg">Loading...</h1>
    </div>
    <div class="flex-1 flex items-center justify-center">
      <span class="text-sm text-admin-muted">Loading layout settings...</span>
    </div>
  </template>

  <template v-else>
    <!-- Error banners -->
    <div v-if="loadError" class="px-6 py-2 bg-red-50 text-red-700 text-sm border-b border-red-200 shrink-0">
      {{ loadError }}
    </div>
    <div v-if="saveError" class="px-6 py-2 bg-red-50 text-red-700 text-sm border-b border-red-200 flex items-center gap-2 shrink-0">
      {{ saveError }}
      <button class="ml-auto text-red-400 hover:text-red-600 bg-transparent border-none cursor-pointer text-xs" @click="saveError = ''">dismiss</button>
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
        <EditorToolbarNav back-label="Appearance" back-to="/themes" title="Layout" />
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
              <span class="toggle-label">Sticky Navigation</span>
            </div>
          </div>
        </div>

        <!-- Posts tab -->
        <div v-if="activeGroup === 'posts'" class="layout-config">
          <div class="config-field" @mouseenter="setHighlight('post-width')" @mouseleave="setHighlight(null)">
            <RangeSlider
              v-model="postWidth"
              :min="20" :max="80"
              label="Reading Width"
              unit="rem"
              :default-value="42"
            />
          </div>
          <div class="config-field" @mouseenter="setHighlight('toc')" @mouseleave="setHighlight(null)">
            <label class="field-label">Table of Contents</label>
            <select v-model="toc" class="field-select">
              <option value="floating">Floating sidebar</option>
              <option value="none">Hidden</option>
            </select>
          </div>
          <div class="config-field">
            <label class="field-label">Post metadata</label>
            <div class="toggle-field">
              <ToggleSwitch v-model="showTags" />
              <span class="toggle-label">Show tags</span>
            </div>
            <div class="toggle-field">
              <ToggleSwitch v-model="showDate" />
              <span class="toggle-label">Show date</span>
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
            <CssUnitInput
              v-model="maxWidth"
              label="Content Max Width"
              unit="rem"
              :min="30"
              :max="120"
            />
          </div>
          <div @mouseenter="setHighlight('grid-min-width')" @mouseleave="setHighlight(null)">
            <CssUnitInput
              v-model="gridMinWidth"
              label="Card Grid Density"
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

.field-label {
  font-size: 0.65rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: #374151;
}

.field-select {
  font-size: 0.8rem;
  padding: 0.35rem 0.5rem;
  border: 1px solid #d1d5db;
  border-radius: 6px;
  background: #fff;
  color: #374151;
  outline: none;
}
.field-select:focus { border-color: #a5b4fc; }

.toggle-field {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}

.toggle-label {
  font-size: 0.8rem;
  color: #374151;
}

/* ── Bottom panel controls ── */
.bottom-controls {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 1.5rem;
  padding: 0.75rem 1rem;
}
</style>
