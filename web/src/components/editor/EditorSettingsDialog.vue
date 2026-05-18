<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import EditorDialog from '@/components/ui/EditorDialog.vue'
import RangeSlider from '@/components/ui/RangeSlider.vue'
import ToggleSwitch from '@/components/ui/ToggleSwitch.vue'
import AppearanceSettings from './AppearanceSettings.vue'
import { getUserPreferences, updateUserPreferences } from '@/api/client'
import { STORAGE_KEYS } from '@/utils/storage-keys'
import { useAdminTheme } from '@/composables/useAdminTheme'

const emit = defineEmits<{ close: []; change: []; 'clear-cache': [] }>()

// Outline rail position (key kept as SIDEBAR_SIDE for prefs continuity with prior versions)
const outlineSide = ref<'left' | 'right'>('right')
// Outline rail placement: inline (docked in editor column) or floating (overlays content).
const outlinePlacement = ref<'inline' | 'floating' | 'pinned'>('inline')
const splitLocked = ref(false)
const splitRatio = ref(50)
const previewLayout = ref<'split' | 'tab'>('split')
const wordWrap = ref(false)
const fontSize = ref(13)
const lineNumbersOn = ref(true)
const tabSize = ref(4)
const showWhitespace = ref(false)
const tabMovesFocus = ref(false)
const vimModeOn = ref(false)
const spellCheckOn = ref(false)
const autosaveInterval = ref(2000)

// Key mapping: localStorage key → preference key (same names for simplicity)
const PREF_KEYS = {
  [STORAGE_KEYS.SIDEBAR_SIDE]: 'sidebar-side',
  [STORAGE_KEYS.SIDEBAR_MODE]: 'sidebar-mode',
  [STORAGE_KEYS.EDITOR_SPLIT_LOCKED]: 'split-locked',
  [STORAGE_KEYS.EDITOR_SPLIT]: 'split-ratio',
  [STORAGE_KEYS.EDITOR_PREVIEW_LAYOUT]: 'preview-layout',
  [STORAGE_KEYS.EDITOR_WORDWRAP]: 'word-wrap',
  [STORAGE_KEYS.EDITOR_FONTSIZE]: 'font-size',
  [STORAGE_KEYS.EDITOR_LINE_NUMBERS]: 'line-numbers',
  [STORAGE_KEYS.EDITOR_TAB_SIZE]: 'tab-size',
  [STORAGE_KEYS.EDITOR_SHOW_WHITESPACE]: 'show-whitespace',
  [STORAGE_KEYS.EDITOR_TAB_MOVES_FOCUS]: 'tab-moves-focus',
  [STORAGE_KEYS.EDITOR_VIM_MODE]: 'vim-mode',
  [STORAGE_KEYS.EDITOR_SPELL_CHECK]: 'spell-check',
  [STORAGE_KEYS.EDITOR_AUTOSAVE_INTERVAL]: 'autosave-interval',
} as const

function loadFromMap(prefs: Record<string, string>) {
  outlineSide.value = (prefs['sidebar-side'] as any) || 'right'
  outlinePlacement.value = (prefs['sidebar-mode'] === 'floating' || prefs['sidebar-mode'] === 'pinned' ? prefs['sidebar-mode'] : 'inline') as 'inline' | 'floating' | 'pinned'
  splitLocked.value = prefs['split-locked'] === '1'
  splitRatio.value = parseFloat(prefs['split-ratio'] ?? '50')
  previewLayout.value = (prefs['preview-layout'] as any) || 'split'
  wordWrap.value = prefs['word-wrap'] === '1'
  fontSize.value = parseInt(prefs['font-size'] ?? '13', 10)
  lineNumbersOn.value = prefs['line-numbers'] !== '0' // default on
  tabSize.value = parseInt(prefs['tab-size'] ?? '4', 10)
  showWhitespace.value = prefs['show-whitespace'] === '1'
  tabMovesFocus.value = prefs['tab-moves-focus'] === '1'
  vimModeOn.value = prefs['vim-mode'] === '1'
  spellCheckOn.value = prefs['spell-check'] === '1'
  autosaveInterval.value = parseInt(prefs['autosave-interval'] ?? '2000', 10)
}

onMounted(async () => {
  // Load from localStorage first (fast)
  const local: Record<string, string> = {}
  for (const [lsKey, prefKey] of Object.entries(PREF_KEYS)) {
    const val = localStorage.getItem(lsKey)
    if (val) local[prefKey] = val
  }
  loadFromMap(local)

  // Then try to load from API (authoritative, overrides local)
  try {
    const { preferences } = await getUserPreferences()
    if (Object.keys(preferences).length > 0) {
      loadFromMap(preferences)
      // Sync API values back to localStorage
      for (const [lsKey, prefKey] of Object.entries(PREF_KEYS)) {
        if (preferences[prefKey]) localStorage.setItem(lsKey, preferences[prefKey])
      }
      emit('change')
    }
  } catch {
    // API unavailable — localStorage values are fine
  }
})

let saveTimer: ReturnType<typeof setTimeout> | null = null

function set(key: string, value: string) {
  // Write to localStorage immediately (fast local cache)
  localStorage.setItem(key, value)
  emit('change')

  // Debounce API save (batch rapid changes like slider drags)
  if (saveTimer) clearTimeout(saveTimer)
  saveTimer = setTimeout(saveToApi, 500)
}

function saveToApi() {
  const prefs: Record<string, string> = {}
  for (const [lsKey, prefKey] of Object.entries(PREF_KEYS)) {
    const val = localStorage.getItem(lsKey)
    if (val) prefs[prefKey] = val
  }
  updateUserPreferences(prefs).catch((e) => { console.warn('Failed to save preferences:', e) })
}

function setOutlineSide(side: 'left' | 'right') { outlineSide.value = side; set(STORAGE_KEYS.SIDEBAR_SIDE, side) }
function setOutlinePlacement(p: 'inline' | 'floating' | 'pinned') { outlinePlacement.value = p; set(STORAGE_KEYS.SIDEBAR_MODE, p) }
function setSplitLocked(locked: boolean) { splitLocked.value = locked; set(STORAGE_KEYS.EDITOR_SPLIT_LOCKED, locked ? '1' : '0') }
function setSplitRatio(ratio: number) { splitRatio.value = Math.max(15, Math.min(85, ratio)); set(STORAGE_KEYS.EDITOR_SPLIT, String(splitRatio.value)) }
function resetSplit() { setSplitRatio(50); setSplitLocked(false) }
function setPreviewLayout(layout: 'split' | 'tab') { previewLayout.value = layout; set(STORAGE_KEYS.EDITOR_PREVIEW_LAYOUT, layout) }
function setWordWrap(wrap: boolean) { wordWrap.value = wrap; set(STORAGE_KEYS.EDITOR_WORDWRAP, wrap ? '1' : '0') }
function setFontSize(size: number) { fontSize.value = Math.max(10, Math.min(24, size)); set(STORAGE_KEYS.EDITOR_FONTSIZE, String(fontSize.value)) }
function setLineNumbersOn(on: boolean) { lineNumbersOn.value = on; set(STORAGE_KEYS.EDITOR_LINE_NUMBERS, on ? '1' : '0') }
function setTabSize(n: number) { tabSize.value = n; set(STORAGE_KEYS.EDITOR_TAB_SIZE, String(n)) }
function setShowWhitespace(on: boolean) { showWhitespace.value = on; set(STORAGE_KEYS.EDITOR_SHOW_WHITESPACE, on ? '1' : '0') }
function setTabMovesFocus(on: boolean) { tabMovesFocus.value = on; set(STORAGE_KEYS.EDITOR_TAB_MOVES_FOCUS, on ? '1' : '0') }
function setVimMode(on: boolean) { vimModeOn.value = on; set(STORAGE_KEYS.EDITOR_VIM_MODE, on ? '1' : '0') }
function setSpellCheck(on: boolean) { spellCheckOn.value = on; set(STORAGE_KEYS.EDITOR_SPELL_CHECK, on ? '1' : '0') }
function setAutosaveInterval(ms: number) { autosaveInterval.value = ms; set(STORAGE_KEYS.EDITOR_AUTOSAVE_INTERVAL, String(ms)) }

// Tab state
type SettingsTab = 'layout' | 'editor' | 'appearance' | 'accessibility'
const activeTab = ref<SettingsTab>('layout')

const categories: { key: SettingsTab; label: string; icon: string }[] = [
  { key: 'layout',        label: 'Layout',        icon: 'i-carbon-template' },
  { key: 'editor',        label: 'Editor',        icon: 'i-carbon-text-font' },
  { key: 'appearance',    label: 'Appearance',    icon: 'i-carbon-color-palette' },
  { key: 'accessibility', label: 'Accessibility', icon: 'i-carbon-accessibility' },
]

// Category filter v1 — case-insensitive label match. Per-setting search
// will come once the dialog hosts enough options (CodeMirror, Plugins,
// AI, Git, etc.) that scanning a single category becomes painful.
const categoryQuery = ref('')
const filteredCategories = computed(() => {
  const q = categoryQuery.value.trim().toLowerCase()
  if (!q) return categories
  return categories.filter(c => c.label.toLowerCase().includes(q))
})

// --- Accessibility: reduce motion / contrast / focus-ring come from
// useAdminTheme so the resolved attributes on <html> stay driven from
// one source of truth.
const {
  reduceMotion, setReduceMotion,
  contrast, setContrast,
  focusRing, setFocusRing,
} = useAdminTheme()
const reduceMotionOptions = [
  { value: 'auto' as const, label: 'Match OS',   desc: 'Follow the system "reduce motion" preference (recommended).' },
  { value: 'on'   as const, label: 'Always on',  desc: 'Force-disable transitions and animations.' },
  { value: 'off'  as const, label: 'Always off', desc: 'Keep full animations even if the OS asks to reduce them.' },
]
const contrastOptions = [
  { value: 'normal' as const, label: 'Normal',  desc: 'Seed-derived palette (your selected colors).' },
  { value: 'high'   as const, label: 'High',    desc: 'WCAG-AAA palette: pure black/white surfaces, deepened accents. Overrides seed and background preset.' },
]
const focusRingOptions = [
  { value: 'default' as const, label: 'Default', desc: 'Standard 2px accent focus outline on keyboard navigation.' },
  { value: 'strong'  as const, label: 'Strong',  desc: 'Thicker 3px outline plus a soft halo for low-vision keyboard users.' },
]
</script>

<template>
  <EditorDialog title="Editor Settings" size="xl" flush-body @close="emit('close')">
    <div class="flex-1 flex min-h-0">
      <!-- Left nav: category list with a filter input. Below the sm
           breakpoint the nav collapses to icon-only (label hidden,
           narrow column) and the search hides — the filter is a power
           feature for wider viewports where it earns its space. -->
      <nav class="w-12 sm:w-44 shrink-0 border-r border-gray-200 bg-gray-50/50 py-3 overflow-y-auto flex flex-col gap-1">
        <div class="hidden sm:block px-3 pb-1">
          <input
            v-model="categoryQuery"
            type="search"
            class="w-full px-2 py-1 text-xs rounded border border-gray-200 bg-white placeholder-gray-400 focus:outline-none focus:border-indigo-300"
            placeholder="Search…"
            aria-label="Filter settings categories"
            @keydown.escape="categoryQuery = ''"
          />
        </div>
        <button
          v-for="cat in filteredCategories"
          :key="cat.key"
          class="flex items-center justify-center sm:justify-start gap-2 w-full text-left px-2 sm:px-4 py-2 text-xs cursor-pointer border-none bg-transparent transition-colors border-l-2"
          :class="activeTab === cat.key
            ? 'border-l-indigo-500 bg-indigo-50 text-indigo-700 font-medium'
            : 'border-l-transparent text-gray-500 hover:bg-gray-100 hover:text-gray-700'"
          :title="cat.label"
          @click="activeTab = cat.key"
        >
          <span :class="cat.icon" class="text-[15px] sm:text-[13px] shrink-0"></span>
          <span class="hidden sm:inline">{{ cat.label }}</span>
        </button>
        <p
          v-if="filteredCategories.length === 0"
          class="hidden sm:block px-3 py-2 text-[11px] text-gray-400 italic"
        >No matches.</p>
      </nav>

      <!-- Right content: scrollable. Each category's content lives inside
           its own v-if block; the old live-layout preview is now scoped
           to the Layout category instead of always being visible. -->
      <div class="flex-1 min-w-0 overflow-y-auto px-5 py-4 space-y-5">
      <!-- Live layout preview — only relevant for Layout settings -->
      <div v-if="activeTab === 'layout'" class="rounded-lg border border-gray-200 bg-gray-50/50 p-3">
        <!-- Window chrome row: pinned rails sit outside the editor frame -->
        <div class="flex gap-1" style="height: 110px">
          <!-- Pinned outline (left, window chrome) -->
          <div v-if="outlinePlacement === 'pinned' && outlineSide === 'left'" class="w-7 shrink-0 rounded-md bg-indigo-50 ring-1 ring-indigo-200/60 flex flex-col items-stretch pt-1 gap-0.5 px-1">
            <div class="h-1 rounded bg-indigo-300" style="width: 70%"></div>
            <div class="h-1 rounded bg-indigo-200" style="width: 90%; margin-left: 3px"></div>
            <div class="h-1 rounded bg-indigo-200" style="width: 60%; margin-left: 3px"></div>
          </div>
        <div class="flex-1 flex flex-col rounded-md border border-gray-300 bg-white overflow-hidden shadow-sm relative">
          <!-- Top bar -->
          <div class="h-3.5 bg-gray-100 border-b border-gray-200 flex items-center px-1.5 gap-1 shrink-0">
            <div class="w-1.5 h-1.5 rounded-full bg-gray-300"></div>
            <div class="w-8 h-1 rounded bg-gray-200"></div>
            <div class="flex-1"></div>
            <div class="w-1.5 h-1.5 rounded bg-gray-300"></div>
            <div class="w-1.5 h-1.5 rounded bg-gray-300"></div>
            <div class="w-6 h-1.5 rounded bg-indigo-200"></div>
          </div>
          <!-- Header -->
          <div class="h-4 border-b border-gray-100 flex items-center px-1.5 shrink-0">
            <div class="w-16 h-1.5 rounded bg-gray-200"></div>
          </div>
          <!-- Format bar -->
          <div class="h-3 border-b border-gray-100 flex items-center px-1.5 gap-1 shrink-0">
            <div class="w-2 h-1 rounded bg-gray-200"></div>
            <div class="w-2 h-1 rounded bg-gray-200"></div>
            <div class="w-2 h-1 rounded bg-gray-200"></div>
          </div>
          <!-- Tab bar (tab mode only) -->
          <div v-if="previewLayout === 'tab'" class="h-3.5 border-b border-gray-200 flex items-center px-1.5 gap-2 shrink-0">
            <div class="px-1 border-b border-indigo-400"><div class="w-4 h-1 rounded bg-indigo-300"></div></div>
            <div class="w-4 h-1 rounded bg-gray-200"></div>
          </div>
          <!-- Body -->
          <div class="flex-1 flex overflow-hidden relative">
            <!-- Outline rail on left, inline (docked in column flow) -->
            <div v-if="outlinePlacement === 'inline' && outlineSide === 'left'" class="w-7 shrink-0 border-r border-gray-200 bg-indigo-50/60 flex flex-col items-stretch pt-1 gap-0.5 px-1">
              <div class="h-1 rounded bg-indigo-300" style="width: 70%"></div>
              <div class="h-1 rounded bg-indigo-200" style="width: 90%; margin-left: 3px"></div>
              <div class="h-1 rounded bg-indigo-200" style="width: 60%; margin-left: 3px"></div>
            </div>
            <!-- Editor pane -->
            <div
              class="bg-[#1e1e2e] flex flex-col p-1 gap-0.5"
              :style="previewLayout === 'split' ? { flex: splitRatio + ' 1 0%' } : { flex: 1 }"
            >
              <div class="h-0.5 rounded bg-[#585b70]" :style="{ width: wordWrap ? '100%' : '70%' }"></div>
              <div class="h-0.5 rounded bg-[#6c7086]" :style="{ width: wordWrap ? '90%' : '110%' }"></div>
              <div class="h-0.5 rounded bg-[#585b70]" :style="{ width: '50%' }"></div>
              <div class="h-0.5 rounded bg-[#6c7086]" :style="{ width: wordWrap ? '80%' : '95%' }"></div>
            </div>
            <!-- Split handle + preview (split mode only) -->
            <template v-if="previewLayout === 'split'">
              <div class="w-0.5 bg-indigo-200 shrink-0"></div>
              <div class="bg-white flex flex-col p-1 gap-0.5" :style="{ flex: (100 - splitRatio) + ' 1 0%' }">
                <div class="w-8 h-1 rounded bg-gray-800"></div>
                <div class="w-10 h-0.5 rounded bg-gray-200"></div>
                <div class="w-6 h-3 rounded bg-gray-100"></div>
              </div>
            </template>
            <!-- Outline rail on right, inline (docked in column flow) -->
            <div v-if="outlinePlacement === 'inline' && outlineSide === 'right'" class="w-7 shrink-0 border-l border-gray-200 bg-indigo-50/60 flex flex-col items-stretch pt-1 gap-0.5 px-1">
              <div class="h-1 rounded bg-indigo-300" style="width: 70%"></div>
              <div class="h-1 rounded bg-indigo-200" style="width: 90%; margin-left: 3px"></div>
              <div class="h-1 rounded bg-indigo-200" style="width: 60%; margin-left: 3px"></div>
            </div>
            <!-- Floating outline overlay (absolute, doesn't push the editor pane) -->
            <div
              v-if="outlinePlacement === 'floating'"
              class="absolute top-0 bottom-0 w-7 bg-indigo-50/95 flex flex-col items-stretch pt-1 gap-0.5 px-1 shadow-md ring-1 ring-indigo-200/60"
              :class="outlineSide === 'left' ? 'left-0' : 'right-0'"
            >
              <div class="h-1 rounded bg-indigo-300" style="width: 70%"></div>
              <div class="h-1 rounded bg-indigo-200" style="width: 90%; margin-left: 3px"></div>
              <div class="h-1 rounded bg-indigo-200" style="width: 60%; margin-left: 3px"></div>
            </div>
          </div>
          <!-- Status bar -->
          <div class="h-2.5 bg-[#1e1e2e] border-t border-[#313244] flex items-center px-1.5 shrink-0">
            <div class="w-1 h-1 rounded-full bg-emerald-400"></div>
          </div>
        </div>
          <!-- Pinned outline (right, window chrome) -->
          <div v-if="outlinePlacement === 'pinned' && outlineSide === 'right'" class="w-7 shrink-0 rounded-md bg-indigo-50 ring-1 ring-indigo-200/60 flex flex-col items-stretch pt-1 gap-0.5 px-1">
            <div class="h-1 rounded bg-indigo-300" style="width: 70%"></div>
            <div class="h-1 rounded bg-indigo-200" style="width: 90%; margin-left: 3px"></div>
            <div class="h-1 rounded bg-indigo-200" style="width: 60%; margin-left: 3px"></div>
          </div>
        </div>
      </div>

      <!-- Layout tab -->
      <div v-if="activeTab === 'layout'" class="space-y-6">
        <!-- Outline rail -->
        <div>
          <h3 class="text-[11px] font-semibold text-gray-400 uppercase tracking-wider mb-3">Outline rail</h3>
          <div class="space-y-4">
            <div class="flex items-center justify-between">
              <div>
                <div class="text-sm text-gray-700">Position</div>
                <div class="text-xs text-gray-400 mt-0.5">Which side of the editor body the Outline panel docks to.</div>
              </div>
              <div class="flex shrink-0 rounded-md border border-gray-200 overflow-hidden">
                <button class="px-3.5 py-1.5 text-xs min-w-[5.5rem] text-center border-none cursor-pointer transition-colors" :class="outlineSide === 'left' ? 'bg-indigo-50 text-indigo-600 font-medium' : 'bg-white text-gray-500 hover:bg-gray-50'" @click="setOutlineSide('left')">Left</button>
                <button class="px-3.5 py-1.5 text-xs min-w-[5.5rem] text-center border-none border-l border-gray-200 cursor-pointer transition-colors" :class="outlineSide === 'right' ? 'bg-indigo-50 text-indigo-600 font-medium' : 'bg-white text-gray-500 hover:bg-gray-50'" @click="setOutlineSide('right')">Right</button>
              </div>
            </div>

            <div class="flex items-center justify-between gap-3">
              <div>
                <div class="text-sm text-gray-700">Placement</div>
                <div class="text-xs text-gray-400 mt-0.5">Inline shares column space; Floating overlays on demand; Pinned is permanent window chrome beside the rail.</div>
              </div>
              <div class="flex shrink-0 rounded-md border border-gray-200 overflow-hidden">
                <button class="px-3.5 py-1.5 text-xs min-w-[5rem] text-center border-none cursor-pointer transition-colors" :class="outlinePlacement === 'inline' ? 'bg-indigo-50 text-indigo-600 font-medium' : 'bg-white text-gray-500 hover:bg-gray-50'" @click="setOutlinePlacement('inline')">Inline</button>
                <button class="px-3.5 py-1.5 text-xs min-w-[5rem] text-center border-none border-l border-gray-200 cursor-pointer transition-colors" :class="outlinePlacement === 'floating' ? 'bg-indigo-50 text-indigo-600 font-medium' : 'bg-white text-gray-500 hover:bg-gray-50'" @click="setOutlinePlacement('floating')">Floating</button>
                <button class="px-3.5 py-1.5 text-xs min-w-[5rem] text-center border-none border-l border-gray-200 cursor-pointer transition-colors" :class="outlinePlacement === 'pinned' ? 'bg-indigo-50 text-indigo-600 font-medium' : 'bg-white text-gray-500 hover:bg-gray-50'" @click="setOutlinePlacement('pinned')">Pinned</button>
              </div>
            </div>
          </div>
        </div>

        <!-- Preview -->
        <div>
          <h3 class="text-[11px] font-semibold text-gray-400 uppercase tracking-wider mb-3">Preview</h3>
          <div class="space-y-4">
            <div class="flex items-center justify-between">
              <div>
                <div class="text-sm text-gray-700">Layout</div>
                <div class="text-xs text-gray-400 mt-0.5">Split: side by side. Tab: full-width swap.</div>
              </div>
              <div class="flex shrink-0 rounded-md border border-gray-200 overflow-hidden">
                <button class="px-3.5 py-1.5 text-xs min-w-[5.5rem] text-center border-none cursor-pointer transition-colors" :class="previewLayout === 'split' ? 'bg-indigo-50 text-indigo-600 font-medium' : 'bg-white text-gray-500 hover:bg-gray-50'" @click="setPreviewLayout('split')">Split</button>
                <button class="px-3.5 py-1.5 text-xs min-w-[5.5rem] text-center border-none border-l border-gray-200 cursor-pointer transition-colors" :class="previewLayout === 'tab' ? 'bg-indigo-50 text-indigo-600 font-medium' : 'bg-white text-gray-500 hover:bg-gray-50'" @click="setPreviewLayout('tab')">Tab</button>
              </div>
            </div>
          </div>
        </div>

        <!-- Split -->
        <div>
          <h3 class="text-[11px] font-semibold text-gray-400 uppercase tracking-wider mb-3">Editor / Preview Split</h3>
          <div class="space-y-4">
            <div class="flex items-center justify-between">
              <div>
                <div class="text-sm text-gray-700">Lock ratio</div>
                <div class="text-xs text-gray-400 mt-0.5">Prevents accidental drag resizing.</div>
              </div>
              <ToggleSwitch :model-value="splitLocked" @update:model-value="setSplitLocked" />
            </div>
            <div>
              <RangeSlider
                :model-value="splitRatio"
                :min="15" :max="85" :step="1"
                label="Ratio" unit="%"
                :default-value="50"
                :snaps="[25, 50, 75]"
                @update:model-value="setSplitRatio($event)"
              />
            </div>
          </div>
        </div>
      </div>

      <!-- Appearance tab -->
      <div v-if="activeTab === 'appearance'" class="space-y-6">
        <AppearanceSettings />
      </div>

      <!-- Accessibility tab -->
      <div v-if="activeTab === 'accessibility'" class="space-y-6">
        <div>
          <h3 class="text-[11px] font-semibold text-gray-400 uppercase tracking-wider mb-3">Vision</h3>
          <div class="space-y-3">
            <div class="text-sm text-gray-700">Contrast</div>
            <div class="space-y-2" role="radiogroup" aria-label="Contrast">
              <label
                v-for="opt in contrastOptions"
                :key="opt.value"
                class="flex items-start gap-2.5 px-3 py-2 rounded-md border border-gray-200 cursor-pointer transition-colors hover:border-indigo-200 hover:bg-indigo-50/40"
                :class="{ 'border-indigo-300 bg-indigo-50/70': contrast === opt.value }"
              >
                <input
                  type="radio"
                  class="mt-0.5"
                  :checked="contrast === opt.value"
                  :value="opt.value"
                  name="admin-contrast"
                  @change="setContrast(opt.value)"
                />
                <div>
                  <div class="text-sm text-gray-700" :class="{ 'text-indigo-700 font-medium': contrast === opt.value }">{{ opt.label }}</div>
                  <div class="text-xs text-gray-400 mt-0.5">{{ opt.desc }}</div>
                </div>
              </label>
            </div>

            <div class="text-sm text-gray-700 pt-2">Focus indicator</div>
            <div class="space-y-2" role="radiogroup" aria-label="Focus indicator">
              <label
                v-for="opt in focusRingOptions"
                :key="opt.value"
                class="flex items-start gap-2.5 px-3 py-2 rounded-md border border-gray-200 cursor-pointer transition-colors hover:border-indigo-200 hover:bg-indigo-50/40"
                :class="{ 'border-indigo-300 bg-indigo-50/70': focusRing === opt.value }"
              >
                <input
                  type="radio"
                  class="mt-0.5"
                  :checked="focusRing === opt.value"
                  :value="opt.value"
                  name="admin-focus-ring"
                  @change="setFocusRing(opt.value)"
                />
                <div>
                  <div class="text-sm text-gray-700" :class="{ 'text-indigo-700 font-medium': focusRing === opt.value }">{{ opt.label }}</div>
                  <div class="text-xs text-gray-400 mt-0.5">{{ opt.desc }}</div>
                </div>
              </label>
            </div>
          </div>
        </div>

        <div>
          <h3 class="text-[11px] font-semibold text-gray-400 uppercase tracking-wider mb-3">Motion</h3>
          <div class="space-y-3">
            <div class="text-xs text-gray-500">
              Disables transitions, animations, and smooth scrolling. Helps with motion sensitivity and on lower-end hardware.
            </div>
            <div class="space-y-2" role="radiogroup" aria-label="Reduce motion">
              <label
                v-for="opt in reduceMotionOptions"
                :key="opt.value"
                class="flex items-start gap-2.5 px-3 py-2 rounded-md border border-gray-200 cursor-pointer transition-colors hover:border-indigo-200 hover:bg-indigo-50/40"
                :class="{ 'border-indigo-300 bg-indigo-50/70': reduceMotion === opt.value }"
              >
                <input
                  type="radio"
                  class="mt-0.5"
                  :checked="reduceMotion === opt.value"
                  :value="opt.value"
                  name="admin-reduce-motion"
                  @change="setReduceMotion(opt.value)"
                />
                <div>
                  <div class="text-sm text-gray-700" :class="{ 'text-indigo-700 font-medium': reduceMotion === opt.value }">{{ opt.label }}</div>
                  <div class="text-xs text-gray-400 mt-0.5">{{ opt.desc }}</div>
                </div>
              </label>
            </div>
          </div>
        </div>

        <div>
          <h3 class="text-[11px] font-semibold text-gray-400 uppercase tracking-wider mb-3">Keyboard</h3>
          <div class="space-y-4">
            <div class="flex items-center justify-between gap-3">
              <div>
                <div class="text-sm text-gray-700">Tab moves focus</div>
                <div class="text-xs text-gray-400 mt-0.5">When on, Tab leaves the editor instead of inserting an indent. Helpful for keyboard-only navigation. Use Esc + Tab as the standard alternative.</div>
              </div>
              <ToggleSwitch :model-value="tabMovesFocus" @update:model-value="setTabMovesFocus" />
            </div>
          </div>
        </div>
      </div>

      <!-- Editor tab -->
      <div v-if="activeTab === 'editor'" class="space-y-6">
        <div>
          <h3 class="text-[11px] font-semibold text-gray-400 uppercase tracking-wider mb-3">Code Editor</h3>
          <div class="space-y-4">
            <div class="flex items-center justify-between">
              <div>
                <div class="text-sm text-gray-700">Word wrap</div>
                <div class="text-xs text-gray-400 mt-0.5">Wrap long lines instead of horizontal scroll.</div>
              </div>
              <ToggleSwitch :model-value="wordWrap" @update:model-value="setWordWrap" />
            </div>
            <div class="flex items-center justify-between">
              <div>
                <div class="text-sm text-gray-700">Line numbers</div>
                <div class="text-xs text-gray-400 mt-0.5">Show the line-number gutter on the left of the editor.</div>
              </div>
              <ToggleSwitch :model-value="lineNumbersOn" @update:model-value="setLineNumbersOn" />
            </div>
            <div class="flex items-center justify-between gap-3">
              <div>
                <div class="text-sm text-gray-700">Tab size</div>
                <div class="text-xs text-gray-400 mt-0.5">Number of spaces a tab character represents and inserts.</div>
              </div>
              <div class="flex shrink-0 rounded-md border border-gray-200 overflow-hidden">
                <button v-for="n in [2, 4, 8]" :key="n"
                  class="px-3.5 py-1.5 text-xs min-w-[3rem] text-center border-none cursor-pointer transition-colors"
                  :class="[
                    tabSize === n ? 'bg-indigo-50 text-indigo-600 font-medium' : 'bg-white text-gray-500 hover:bg-gray-50',
                    n !== 2 ? 'border-l border-gray-200' : '',
                  ]"
                  @click="setTabSize(n)"
                >{{ n }}</button>
              </div>
            </div>
            <div class="flex items-center justify-between">
              <div>
                <div class="text-sm text-gray-700">Show whitespace</div>
                <div class="text-xs text-gray-400 mt-0.5">Render spaces and tabs as faint visible characters.</div>
              </div>
              <ToggleSwitch :model-value="showWhitespace" @update:model-value="setShowWhitespace" />
            </div>
            <div class="flex items-center justify-between">
              <div>
                <div class="text-sm text-gray-700">Vim mode</div>
                <div class="text-xs text-gray-400 mt-0.5">Modal editing with Vim keybindings (motions, operators, ex commands). Esc returns to Normal mode.</div>
              </div>
              <ToggleSwitch :model-value="vimModeOn" @update:model-value="setVimMode" />
            </div>
            <div class="flex items-center justify-between">
              <div>
                <div class="text-sm text-gray-700">Spell check</div>
                <div class="text-xs text-gray-400 mt-0.5">Show browser spell-check underlines in the editor. Right-click a flagged word for suggestions.</div>
              </div>
              <ToggleSwitch :model-value="spellCheckOn" @update:model-value="setSpellCheck" />
            </div>
            <div class="flex items-center justify-between gap-3">
              <div>
                <div class="text-sm text-gray-700">Local draft autosave</div>
                <div class="text-xs text-gray-400 mt-0.5">How long after the last keystroke we persist the in-progress draft to localStorage.</div>
              </div>
              <div class="flex shrink-0 rounded-md border border-gray-200 overflow-hidden">
                <button v-for="opt in [{ ms: 500, label: 'Fast' }, { ms: 2000, label: 'Normal' }, { ms: 5000, label: 'Relaxed' }]"
                  :key="opt.ms"
                  class="px-3.5 py-1.5 text-xs min-w-[5rem] text-center border-none cursor-pointer transition-colors"
                  :class="[
                    autosaveInterval === opt.ms ? 'bg-indigo-50 text-indigo-600 font-medium' : 'bg-white text-gray-500 hover:bg-gray-50',
                    opt.ms !== 500 ? 'border-l border-gray-200' : '',
                  ]"
                  @click="setAutosaveInterval(opt.ms)"
                >{{ opt.label }}</button>
              </div>
            </div>
            <div>
              <RangeSlider
                :model-value="fontSize"
                :min="10" :max="24" :step="1"
                label="Font size" unit="px"
                :default-value="13"
                :snaps="[10, 13, 16, 20, 24]"
                @update:model-value="setFontSize($event)"
              />
            </div>
          </div>
        </div>


        <!-- Cache -->
        <div>
          <h3 class="text-[11px] font-semibold text-gray-400 uppercase tracking-wider mb-3">Cache</h3>
          <div class="flex items-center justify-between">
            <div>
              <div class="text-sm text-gray-700">Preview cache</div>
              <div class="text-xs text-gray-400 mt-0.5">Cached previews load instantly. Max 20 posts.</div>
            </div>
            <button
              class="px-3 py-1.5 text-xs rounded-md border border-gray-200 text-gray-500 bg-white hover:bg-gray-50 hover:border-red-200 hover:text-red-500 cursor-pointer transition-colors"
              @click="emit('clear-cache')"
            >Clear all</button>
          </div>
        </div>
      </div>
      </div><!-- /right content -->
    </div><!-- /flex split -->
  </EditorDialog>
</template>
