<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { useRouter } from 'vue-router'
import { getLayout, updateLayout, triggerBuild } from '@/api/client'
import { useSaveState } from '@/composables/useSaveState'
import { usePageLoad } from '@/composables/usePageLoad'
import UiEditor from '@/components/ui/UiEditor.vue'
import type { UiEditorGroup } from '@/components/ui/UiEditor.vue'
import FixturePreview from '@/components/ui/FixturePreview.vue'
import CssUnitInput from '@/components/ui/CssUnitInput.vue'

const router = useRouter()

const groups: UiEditorGroup[] = [
  { key: 'layout', label: 'Layout', icon: 'i-carbon-fit-to-width' },
]
const activeGroup = ref('layout')

const building = ref(false)
const maxWidth = ref(48)
const stickyNav = ref(false)
const gridMinWidth = ref(16)
const originalMaxWidth = ref(48)
const originalStickyNav = ref(false)
const originalGridMinWidth = ref(16)
const { saving, saveStatus, error: saveError, save: doSave } = useSaveState()

const isDirty = computed(() =>
  maxWidth.value !== originalMaxWidth.value
  || stickyNav.value !== originalStickyNav.value
  || gridMinWidth.value !== originalGridMinWidth.value
)

const loadError = ref('')
const { loading } = usePageLoad(async () => {
  const data = await getLayout()
  maxWidth.value = data.max_width
  stickyNav.value = data.sticky_nav
  gridMinWidth.value = data.grid_min_width
  originalMaxWidth.value = data.max_width
  originalStickyNav.value = data.sticky_nav
  originalGridMinWidth.value = data.grid_min_width
}, loadError)

const fixtureRef = ref<InstanceType<typeof FixturePreview> | null>(null)

function syncLayoutPreview() {
  try {
    const doc = fixtureRef.value?.previewRef?.contentDocument
    if (!doc) return
    doc.documentElement.style.setProperty('--max-width', `${maxWidth.value}rem`)
    doc.documentElement.style.setProperty('--grid-min-width', `${gridMinWidth.value}rem`)
    // Sticky nav
    let style = doc.getElementById('sakka-sticky-nav')
    if (stickyNav.value) {
      if (!style) {
        style = doc.createElement('style')
        style.id = 'sakka-sticky-nav'
        doc.head.appendChild(style)
      }
      style.textContent = '.site-nav { position: sticky; top: 0; z-index: 100; background: var(--bg); }'
    } else if (style) {
      style.remove()
    }
  } catch { /* iframe not ready */ }
}

watch([maxWidth, stickyNav, gridMinWidth], () => syncLayoutPreview())

function resetAll() {
  maxWidth.value = originalMaxWidth.value
  stickyNav.value = originalStickyNav.value
  gridMinWidth.value = originalGridMinWidth.value
}


function save() {
  doSave(async () => {
    building.value = true
    try {
      await updateLayout({
        max_width: maxWidth.value,
        sticky_nav: stickyNav.value,
        grid_min_width: gridMinWidth.value,
      })
      originalMaxWidth.value = maxWidth.value
      originalStickyNav.value = stickyNav.value
      originalGridMinWidth.value = gridMinWidth.value
      await triggerBuild()
      fixtureRef.value?.renderPreview()
    } finally {
      building.value = false
    }
  })
}

// --- Preview highlight: show which elements a setting affects ---
const HIGHLIGHT_SELECTORS: Record<string, string> = {
  'max-width': '.site-nav, main, footer',
  'sticky-nav': '.site-nav',
  'grid-min-width': '.space-grid',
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
    <div class="px-8 py-5 bg-white border-b border-gray-200 shrink-0">
      <h1 class="text-xl font-semibold text-gray-900">Loading...</h1>
    </div>
    <div class="flex-1 flex items-center justify-center">
      <span class="text-sm text-gray-400">Loading layout settings...</span>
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
        <button
          class="text-sm text-gray-500 hover:text-gray-900 bg-transparent border-none cursor-pointer flex items-center gap-1 px-2 py-1 rounded hover:bg-gray-100 transition-colors"
          @click="router.push('/themes')"
        >
          <div class="i-carbon-arrow-left text-base"></div>
          Appearance
        </button>
        <span class="text-sm font-semibold text-gray-900">Layout</span>
      </template>

      <template #preview>
        <FixturePreview ref="fixtureRef" theme="default" class="flex-1" @loaded="syncLayoutPreview" />
      </template>

      <template #config>
        <div class="layout-config">
          <div class="config-field" @mouseenter="setHighlight('sticky-nav')" @mouseleave="setHighlight(null)">
            <div class="config-label-row">
              <label class="config-label">Sticky Navigation</label>
              <button
                v-if="stickyNav !== originalStickyNav"
                class="config-reset"
                title="Reset to saved value"
                @click="stickyNav = originalStickyNav"
              >
                <div class="i-carbon-undo text-xs"></div>
              </button>
            </div>
            <label class="toggle-row">
              <input
                type="checkbox"
                v-model="stickyNav"
                class="toggle-input"
              />
              <span class="toggle-label">{{ stickyNav ? 'On' : 'Off' }}</span>
            </label>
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
  gap: 0.35rem;
}

.config-label-row {
  display: flex;
  align-items: center;
  gap: 0.35rem;
}

.config-label {
  font-size: 0.75rem;
  font-weight: 600;
  color: var(--c-fg, #1a1a1a);
  text-transform: uppercase;
  letter-spacing: 0.04em;
}

.config-reset {
  color: #d1d5db;
  background: none;
  border: none;
  cursor: pointer;
  padding: 0.1rem;
  border-radius: 3px;
  display: flex;
  align-items: center;
}
.config-reset:hover { color: #6366f1; }

.toggle-row {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  cursor: pointer;
}

.toggle-input {
  accent-color: var(--c-accent, #6366f1);
  width: 1rem;
  height: 1rem;
}

.toggle-label {
  font-size: 0.875rem;
  color: var(--c-fg, #1a1a1a);
}

/* ── Bottom panel controls ── */
.bottom-controls {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 1.5rem;
  padding: 0.75rem 1rem;
}
</style>
