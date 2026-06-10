<script setup lang="ts">
import { ref, computed, watch, nextTick, onMounted, provide, readonly } from 'vue'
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

// Search across ALL settings. Each entry's id matches a
// data-setting-id attribute on the corresponding row in the right
// pane so we can jump-to-and-highlight on result selection.
interface SettingsEntry {
  id: string
  category: SettingsTab
  label: string
  description: string
  /** Extra search terms — option labels, alternative names, etc. */
  keywords?: string
}
const settingsIndex: SettingsEntry[] = [
  // Layout
  { id: 'outline-position',  category: 'layout', label: 'Outline rail position', description: 'Which side of the editor body the Outline panel docks to.', keywords: 'left right side' },
  { id: 'outline-placement', category: 'layout', label: 'Outline placement', description: 'Inline shares column space; Floating overlays; Pinned is permanent window chrome.', keywords: 'inline floating pinned overlay docked' },
  { id: 'preview-layout',    category: 'layout', label: 'Preview layout', description: 'Split side by side or Tab full-width swap.', keywords: 'split tab' },
  { id: 'split-lock',        category: 'layout', label: 'Lock editor / preview split ratio', description: 'Prevents accidental drag resizing.' },
  { id: 'split-ratio',       category: 'layout', label: 'Editor / preview split ratio', description: 'Percentage of width given to the editor pane.' },

  // Editor
  { id: 'word-wrap',         category: 'editor', label: 'Word wrap', description: 'Wrap long lines instead of horizontal scroll.' },
  { id: 'line-numbers',      category: 'editor', label: 'Line numbers', description: 'Show the line-number gutter on the left of the editor.', keywords: 'gutter' },
  { id: 'tab-size',          category: 'editor', label: 'Tab size', description: 'Number of spaces a tab character represents and inserts.', keywords: 'indent 2 4 8' },
  { id: 'show-whitespace',   category: 'editor', label: 'Show whitespace', description: 'Render spaces and tabs as faint visible characters.', keywords: 'invisible characters dots' },
  { id: 'vim-mode',          category: 'editor', label: 'Vim mode', description: 'Modal editing with Vim keybindings. Esc returns to Normal mode.', keywords: 'modal keymap' },
  { id: 'spell-check',       category: 'editor', label: 'Spell check', description: 'Show browser spell-check underlines in the editor.', keywords: 'spelling typos' },
  { id: 'autosave-interval', category: 'editor', label: 'Local draft autosave', description: 'Debounce after the last keystroke before persisting drafts to localStorage.', keywords: 'save debounce timer' },
  { id: 'font-size',         category: 'editor', label: 'Editor font size', description: 'Font size of the code editor in pixels.' },

  // Appearance
  { id: 'theme-mode',        category: 'appearance', label: 'Theme mode', description: 'Auto, Light, or Dark.', keywords: 'dark light auto color scheme' },
  { id: 'seed',              category: 'appearance', label: 'Seed color', description: 'All other admin colors are derived from this seed.', keywords: 'color picker accent palette' },
  { id: 'bg-preset',         category: 'appearance', label: 'Background preset', description: 'Paper (warm cream), Slate (cool gray), Off-white, or Sepia.', keywords: 'paper slate white sepia background' },
  { id: 'font-display',      category: 'appearance', label: 'Display font', description: 'Serif or Sans for title text.', keywords: 'serif sans typography font' },
  { id: 'rail-style',        category: 'appearance', label: 'Rail style', description: 'Always dark, or follow the resolved theme.', keywords: 'sidebar rail' },
  { id: 'editor-theme',      category: 'appearance', label: 'Code editor theme', description: 'Match app, Always light, or Always dark.', keywords: 'codemirror cm6' },

  // Accessibility
  { id: 'contrast',          category: 'accessibility', label: 'Contrast', description: 'Normal seed-derived palette or WCAG-AAA high contrast.', keywords: 'wcag aaa accessibility contrast' },
  { id: 'focus-ring',        category: 'accessibility', label: 'Focus indicator', description: 'Default 2px or strong 3px keyboard focus outline.', keywords: 'keyboard outline focus' },
  { id: 'reduce-motion',     category: 'accessibility', label: 'Reduce motion', description: 'Match OS, Always on, Always off.', keywords: 'animation transition motion' },
  { id: 'tab-moves-focus',   category: 'accessibility', label: 'Tab moves focus', description: 'When on, Tab leaves the editor instead of inserting an indent.', keywords: 'keyboard tab' },
]

const searchQuery = ref('')
const searchResults = computed(() => {
  const q = searchQuery.value.trim().toLowerCase()
  if (!q) return []
  return settingsIndex.filter(s => {
    const haystack = `${s.label} ${s.description} ${s.keywords ?? ''} ${categories.find(c => c.key === s.category)?.label ?? ''}`.toLowerCase()
    return haystack.includes(q)
  }).slice(0, 12)
})

// Filtering is "active" when the user has typed something AND there's
// at least one match. A query with zero matches falls back to showing
// everything — per user feedback: "if it finds nothing then we just
// show everything".
const isFiltering = computed(() => searchQuery.value.trim() !== '' && searchResults.value.length > 0)
const matchingIds = computed<Set<string>>(() => new Set(searchResults.value.map(r => r.id)))
const matchingCategories = computed<Set<SettingsTab>>(() => new Set(searchResults.value.map(r => r.category)))

const visibleCategories = computed(() => {
  if (!isFiltering.value) return categories
  return categories.filter(c => matchingCategories.value.has(c.key))
})

// True when the given setting should be visible right now. Used in
// the right pane's settings rows: when filtering, only matched rows
// show; otherwise all rows show.
function isSettingVisible(id: string): boolean {
  return !isFiltering.value || matchingIds.value.has(id)
}

// Expose search context to nested settings components (e.g.
// AppearanceSettings) so they can apply the same v-show pattern to
// their own rows without prop-drilling.
provide('settingsSearchContext', {
  isFiltering: readonly(isFiltering),
  matchingIds: readonly(matchingIds),
  isSettingVisible,
})

// Auto-switch activeTab to a matching category when the current tab
// gets filtered out. Avoids staring at a blank pane while typing.
watch([isFiltering, matchingCategories], () => {
  if (isFiltering.value && !matchingCategories.value.has(activeTab.value)) {
    const first = visibleCategories.value[0]
    if (first) activeTab.value = first.key
  }
})

// Keyboard navigation in the search results dropdown.
const highlightedResultIdx = ref(0)
watch(searchResults, () => { highlightedResultIdx.value = 0 })

// Keep the highlighted result scrolled into view as the user arrows
// past the dropdown's max-height overflow. block:'nearest' keeps the
// scroll minimal — no jump when the item is already visible.
watch(highlightedResultIdx, async (idx) => {
  await nextTick()
  const el = document.getElementById(`settings-search-result-${idx}`)
  el?.scrollIntoView({ block: 'nearest' })
})

function onSearchKeydown(e: KeyboardEvent) {
  const results = searchResults.value
  if (!results.length) return
  switch (e.key) {
    case 'ArrowDown':
      e.preventDefault()
      highlightedResultIdx.value = Math.min(highlightedResultIdx.value + 1, results.length - 1)
      break
    case 'ArrowUp':
      e.preventDefault()
      highlightedResultIdx.value = Math.max(highlightedResultIdx.value - 1, 0)
      break
    case 'Enter':
      e.preventDefault()
      selectSearchResult(results[highlightedResultIdx.value]!)
      break
  }
}

function categoryLabelFor(cat: SettingsTab): string {
  return categories.find(c => c.key === cat)?.label ?? cat
}

// Template ref to the AppearanceSettings instance so we can pop its
// Advanced collapsible when search navigates to a setting nested
// inside it (rail-style, editor-theme).
const appearanceRef = ref<{ expandAdvanced: () => void } | null>(null)

/** Click a result: switch to that setting's category, then scroll the
 *  matching row into view and flash a brief highlight. */
async function selectSearchResult(entry: SettingsEntry) {
  activeTab.value = entry.category
  searchQuery.value = ''
  await nextTick()
  if (entry.category === 'appearance' && (entry.id === 'rail-style' || entry.id === 'editor-theme')) {
    appearanceRef.value?.expandAdvanced()
    await nextTick()
  }
  const el = document.querySelector(`[data-setting-id="${entry.id}"]`) as HTMLElement | null
  if (!el) return
  el.scrollIntoView({ block: 'center', behavior: 'smooth' })
  el.classList.add('setting-highlight')
  setTimeout(() => el.classList.remove('setting-highlight'), 1500)
}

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
    <template #header>
      <div class="relative w-full max-w-md">
        <span class="i-carbon-search absolute left-2.5 top-1/2 -translate-y-1/2 text-admin-muted text-xs" aria-hidden="true"></span>
        <input
          v-model="searchQuery"
          type="search"
          class="w-full pl-7 pr-7 py-1 text-xs rounded border border-admin-border bg-admin-surface text-admin-fg placeholder-admin-muted focus:outline-none focus:border-admin-accent"
          placeholder="Search settings…"
          aria-label="Search settings"
          aria-autocomplete="list"
          :aria-activedescendant="searchResults.length ? `settings-search-result-${highlightedResultIdx}` : undefined"
          @keydown.escape="searchQuery = ''"
          @keydown="onSearchKeydown"
        />
        <button
          v-if="searchQuery"
          type="button"
          class="absolute right-1.5 top-1/2 -translate-y-1/2 text-admin-muted hover:text-admin-fg bg-transparent border-none cursor-pointer p-0.5"
          aria-label="Clear search"
          @click="searchQuery = ''"
        ><span class="i-carbon-close text-xs"></span></button>
        <div
          v-if="searchQuery && searchResults.length"
          class="absolute left-0 right-0 top-full mt-1 bg-admin-surface border border-admin-border rounded-md shadow-lg max-h-72 overflow-y-auto z-10"
        >
          <button
            v-for="(r, idx) in searchResults"
            :id="`settings-search-result-${idx}`"
            :key="r.id"
            role="option"
            :aria-selected="idx === highlightedResultIdx"
            class="w-full text-left px-3 py-2 text-xs cursor-pointer border-none border-b border-admin-border last:border-b-0 transition-colors"
            :class="idx === highlightedResultIdx ? 'bg-admin-accent-soft' : 'bg-admin-surface hover:bg-admin-accent-soft'"
            @mouseenter="highlightedResultIdx = idx"
            @click="selectSearchResult(r)"
          >
            <div class="flex items-center justify-between gap-2">
              <span class="text-admin-fg font-medium truncate">{{ r.label }}</span>
              <span class="text-[10px] text-admin-accent shrink-0">{{ categoryLabelFor(r.category) }}</span>
            </div>
            <div class="text-[11px] text-admin-muted mt-0.5 truncate">{{ r.description }}</div>
          </button>
        </div>
        <div
          v-else-if="searchQuery && searchResults.length === 0"
          class="absolute left-0 right-0 top-full mt-1 bg-admin-surface border border-admin-border rounded-md shadow-lg z-10 px-3 py-2 text-xs text-admin-muted italic"
        >No settings match "{{ searchQuery }}"</div>
      </div>
    </template>
    <div class="flex-1 flex min-h-0">
      <!-- Left nav: category list. The search moved into the dialog
           title bar (v2) so the nav can stay clean and full-height.
           When a search filter is active, only categories that have
           matching settings show. -->
      <nav class="w-12 sm:w-44 shrink-0 border-r border-admin-border bg-admin-bg py-3 overflow-y-auto">
        <button
          v-for="cat in visibleCategories"
          :key="cat.key"
          class="flex items-center justify-center sm:justify-start gap-2 w-full text-left px-2 sm:px-4 py-2 text-xs cursor-pointer border-none bg-transparent transition-colors border-l-2"
          :class="activeTab === cat.key
            ? 'border-l-admin-accent bg-admin-accent-soft text-admin-accent font-medium'
            : 'border-l-transparent text-admin-muted hover:bg-admin-accent-soft hover:text-admin-fg'"
          :title="cat.label"
          @click="activeTab = cat.key"
        >
          <span :class="cat.icon" class="text-[15px] sm:text-[13px] shrink-0"></span>
          <span class="hidden sm:inline">{{ cat.label }}</span>
        </button>
      </nav>

      <!-- Right content: scrollable. Each category's content lives inside
           its own v-if block; the old live-layout preview is now scoped
           to the Layout category instead of always being visible. -->
      <div class="flex-1 min-w-0 overflow-y-auto px-5 py-4 space-y-5">
      <!-- Live layout preview — only relevant for Layout settings -->
      <div v-if="activeTab === 'layout'" class="rounded-lg border border-admin-border bg-admin-bg p-3">
        <!-- Window chrome row: pinned rails sit outside the editor frame -->
        <div class="flex gap-1" style="height: 110px">
          <!-- Pinned outline (left, window chrome) -->
          <div v-if="outlinePlacement === 'pinned' && outlineSide === 'left'" class="w-7 shrink-0 rounded-md bg-admin-accent-soft ring-1 ring-admin-accent flex flex-col items-stretch pt-1 gap-0.5 px-1">
            <div class="h-1 rounded bg-admin-accent" style="width: 70%"></div>
            <div class="h-1 rounded bg-admin-accent" style="width: 90%; margin-left: 3px"></div>
            <div class="h-1 rounded bg-admin-accent" style="width: 60%; margin-left: 3px"></div>
          </div>
        <div class="flex-1 flex flex-col rounded-md border border-admin-border bg-admin-surface overflow-hidden shadow-sm relative">
          <!-- Top bar -->
          <div class="h-3.5 bg-admin-bg border-b border-admin-border flex items-center px-1.5 gap-1 shrink-0">
            <div class="w-1.5 h-1.5 rounded-full bg-admin-border"></div>
            <div class="w-8 h-1 rounded bg-admin-border"></div>
            <div class="flex-1"></div>
            <div class="w-1.5 h-1.5 rounded bg-admin-border"></div>
            <div class="w-1.5 h-1.5 rounded bg-admin-border"></div>
            <div class="w-6 h-1.5 rounded bg-admin-accent"></div>
          </div>
          <!-- Header -->
          <div class="h-4 border-b border-admin-border flex items-center px-1.5 shrink-0">
            <div class="w-16 h-1.5 rounded bg-admin-border"></div>
          </div>
          <!-- Format bar -->
          <div class="h-3 border-b border-admin-border flex items-center px-1.5 gap-1 shrink-0">
            <div class="w-2 h-1 rounded bg-admin-border"></div>
            <div class="w-2 h-1 rounded bg-admin-border"></div>
            <div class="w-2 h-1 rounded bg-admin-border"></div>
          </div>
          <!-- Tab bar (tab mode only) -->
          <div v-if="previewLayout === 'tab'" class="h-3.5 border-b border-admin-border flex items-center px-1.5 gap-2 shrink-0">
            <div class="px-1 border-b border-admin-accent"><div class="w-4 h-1 rounded bg-admin-accent"></div></div>
            <div class="w-4 h-1 rounded bg-admin-border"></div>
          </div>
          <!-- Body -->
          <div class="flex-1 flex overflow-hidden relative">
            <!-- Outline rail on left, inline (docked in column flow) -->
            <div v-if="outlinePlacement === 'inline' && outlineSide === 'left'" class="w-7 shrink-0 border-r border-admin-border bg-admin-accent-soft flex flex-col items-stretch pt-1 gap-0.5 px-1">
              <div class="h-1 rounded bg-admin-accent" style="width: 70%"></div>
              <div class="h-1 rounded bg-admin-accent" style="width: 90%; margin-left: 3px"></div>
              <div class="h-1 rounded bg-admin-accent" style="width: 60%; margin-left: 3px"></div>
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
              <div class="w-0.5 bg-admin-accent shrink-0"></div>
              <div class="bg-admin-surface flex flex-col p-1 gap-0.5" :style="{ flex: (100 - splitRatio) + ' 1 0%' }">
                <div class="w-8 h-1 rounded bg-admin-fg"></div>
                <div class="w-10 h-0.5 rounded bg-admin-border"></div>
                <div class="w-6 h-3 rounded bg-admin-bg"></div>
              </div>
            </template>
            <!-- Outline rail on right, inline (docked in column flow) -->
            <div v-if="outlinePlacement === 'inline' && outlineSide === 'right'" class="w-7 shrink-0 border-l border-admin-border bg-admin-accent-soft flex flex-col items-stretch pt-1 gap-0.5 px-1">
              <div class="h-1 rounded bg-admin-accent" style="width: 70%"></div>
              <div class="h-1 rounded bg-admin-accent" style="width: 90%; margin-left: 3px"></div>
              <div class="h-1 rounded bg-admin-accent" style="width: 60%; margin-left: 3px"></div>
            </div>
            <!-- Floating outline overlay (absolute, doesn't push the editor pane) -->
            <div
              v-if="outlinePlacement === 'floating'"
              class="absolute top-0 bottom-0 w-7 bg-admin-accent-soft flex flex-col items-stretch pt-1 gap-0.5 px-1 shadow-md ring-1 ring-admin-accent"
              :class="outlineSide === 'left' ? 'left-0' : 'right-0'"
            >
              <div class="h-1 rounded bg-admin-accent" style="width: 70%"></div>
              <div class="h-1 rounded bg-admin-accent" style="width: 90%; margin-left: 3px"></div>
              <div class="h-1 rounded bg-admin-accent" style="width: 60%; margin-left: 3px"></div>
            </div>
          </div>
          <!-- Status bar -->
          <div class="h-2.5 bg-[#1e1e2e] border-t border-[#313244] flex items-center px-1.5 shrink-0">
            <div class="w-1 h-1 rounded-full bg-emerald-400"></div>
          </div>
        </div>
          <!-- Pinned outline (right, window chrome) -->
          <div v-if="outlinePlacement === 'pinned' && outlineSide === 'right'" class="w-7 shrink-0 rounded-md bg-admin-accent-soft ring-1 ring-admin-accent flex flex-col items-stretch pt-1 gap-0.5 px-1">
            <div class="h-1 rounded bg-admin-accent" style="width: 70%"></div>
            <div class="h-1 rounded bg-admin-accent" style="width: 90%; margin-left: 3px"></div>
            <div class="h-1 rounded bg-admin-accent" style="width: 60%; margin-left: 3px"></div>
          </div>
        </div>
      </div>

      <!-- Layout tab -->
      <div v-if="activeTab === 'layout'" class="space-y-6">
        <!-- Outline rail -->
        <div>
          <h3 class="text-[11px] font-semibold text-admin-muted uppercase tracking-wider mb-3">Outline rail</h3>
          <div class="space-y-4">
            <div class="flex items-center justify-between" data-setting-id="outline-position" v-show="isSettingVisible('outline-position')">
              <div>
                <div class="text-sm text-admin-fg">Position</div>
                <div class="text-xs text-admin-muted mt-0.5">Which side of the editor body the Outline panel docks to.</div>
              </div>
              <div class="flex shrink-0 rounded-md border border-admin-border overflow-hidden">
                <button class="px-3.5 py-1.5 text-xs min-w-[5.5rem] text-center border-none cursor-pointer transition-colors" :class="outlineSide === 'left' ? 'bg-admin-accent-soft text-admin-accent font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'" @click="setOutlineSide('left')">Left</button>
                <button class="px-3.5 py-1.5 text-xs min-w-[5.5rem] text-center border-none border-l border-admin-border cursor-pointer transition-colors" :class="outlineSide === 'right' ? 'bg-admin-accent-soft text-admin-accent font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'" @click="setOutlineSide('right')">Right</button>
              </div>
            </div>

            <div class="flex items-center justify-between gap-3" data-setting-id="outline-placement" v-show="isSettingVisible('outline-placement')">
              <div>
                <div class="text-sm text-admin-fg">Placement</div>
                <div class="text-xs text-admin-muted mt-0.5">Inline shares column space; Floating overlays on demand; Pinned is permanent window chrome beside the rail.</div>
              </div>
              <div class="flex shrink-0 rounded-md border border-admin-border overflow-hidden">
                <button class="px-3.5 py-1.5 text-xs min-w-[5rem] text-center border-none cursor-pointer transition-colors" :class="outlinePlacement === 'inline' ? 'bg-admin-accent-soft text-admin-accent font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'" @click="setOutlinePlacement('inline')">Inline</button>
                <button class="px-3.5 py-1.5 text-xs min-w-[5rem] text-center border-none border-l border-admin-border cursor-pointer transition-colors" :class="outlinePlacement === 'floating' ? 'bg-admin-accent-soft text-admin-accent font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'" @click="setOutlinePlacement('floating')">Floating</button>
                <button class="px-3.5 py-1.5 text-xs min-w-[5rem] text-center border-none border-l border-admin-border cursor-pointer transition-colors" :class="outlinePlacement === 'pinned' ? 'bg-admin-accent-soft text-admin-accent font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'" @click="setOutlinePlacement('pinned')">Pinned</button>
              </div>
            </div>
          </div>
        </div>

        <!-- Preview -->
        <div>
          <h3 class="text-[11px] font-semibold text-admin-muted uppercase tracking-wider mb-3">Preview</h3>
          <div class="space-y-4">
            <div class="flex items-center justify-between" data-setting-id="preview-layout" v-show="isSettingVisible('preview-layout')">
              <div>
                <div class="text-sm text-admin-fg">Layout</div>
                <div class="text-xs text-admin-muted mt-0.5">Split: side by side. Tab: full-width swap.</div>
              </div>
              <div class="flex shrink-0 rounded-md border border-admin-border overflow-hidden">
                <button class="px-3.5 py-1.5 text-xs min-w-[5.5rem] text-center border-none cursor-pointer transition-colors" :class="previewLayout === 'split' ? 'bg-admin-accent-soft text-admin-accent font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'" @click="setPreviewLayout('split')">Split</button>
                <button class="px-3.5 py-1.5 text-xs min-w-[5.5rem] text-center border-none border-l border-admin-border cursor-pointer transition-colors" :class="previewLayout === 'tab' ? 'bg-admin-accent-soft text-admin-accent font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft'" @click="setPreviewLayout('tab')">Tab</button>
              </div>
            </div>
          </div>
        </div>

        <!-- Split -->
        <div>
          <h3 class="text-[11px] font-semibold text-admin-muted uppercase tracking-wider mb-3">Editor / Preview Split</h3>
          <div class="space-y-4">
            <div class="flex items-center justify-between" data-setting-id="split-lock" v-show="isSettingVisible('split-lock')">
              <div>
                <div class="text-sm text-admin-fg">Lock ratio</div>
                <div class="text-xs text-admin-muted mt-0.5">Prevents accidental drag resizing.</div>
              </div>
              <ToggleSwitch :model-value="splitLocked" @update:model-value="setSplitLocked" />
            </div>
            <div data-setting-id="split-ratio" v-show="isSettingVisible('split-ratio')">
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
        <AppearanceSettings ref="appearanceRef" />
      </div>

      <!-- Accessibility tab -->
      <div v-if="activeTab === 'accessibility'" class="space-y-6">
        <div>
          <h3 class="text-[11px] font-semibold text-admin-muted uppercase tracking-wider mb-3">Vision</h3>
          <div class="space-y-3" data-setting-id="contrast" v-show="isSettingVisible('contrast') || isSettingVisible('focus-ring')">
            <div class="text-sm text-admin-fg">Contrast</div>
            <div class="space-y-2" role="radiogroup" aria-label="Contrast">
              <label
                v-for="opt in contrastOptions"
                :key="opt.value"
                class="flex items-start gap-2.5 px-3 py-2 rounded-md border border-admin-border cursor-pointer transition-colors hover:border-admin-accent hover:bg-admin-accent-soft"
                :class="{ 'border-admin-accent bg-admin-accent-soft': contrast === opt.value }"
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
                  <div class="text-sm text-admin-fg" :class="{ 'text-admin-accent font-medium': contrast === opt.value }">{{ opt.label }}</div>
                  <div class="text-xs text-admin-muted mt-0.5">{{ opt.desc }}</div>
                </div>
              </label>
            </div>

            <div class="text-sm text-admin-fg pt-2" data-setting-id="focus-ring">Focus indicator</div>
            <div class="space-y-2" role="radiogroup" aria-label="Focus indicator">
              <label
                v-for="opt in focusRingOptions"
                :key="opt.value"
                class="flex items-start gap-2.5 px-3 py-2 rounded-md border border-admin-border cursor-pointer transition-colors hover:border-admin-accent hover:bg-admin-accent-soft"
                :class="{ 'border-admin-accent bg-admin-accent-soft': focusRing === opt.value }"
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
                  <div class="text-sm text-admin-fg" :class="{ 'text-admin-accent font-medium': focusRing === opt.value }">{{ opt.label }}</div>
                  <div class="text-xs text-admin-muted mt-0.5">{{ opt.desc }}</div>
                </div>
              </label>
            </div>
          </div>
        </div>

        <div data-setting-id="reduce-motion" v-show="isSettingVisible('reduce-motion')">
          <h3 class="text-[11px] font-semibold text-admin-muted uppercase tracking-wider mb-3">Motion</h3>
          <div class="space-y-3">
            <div class="text-xs text-admin-muted">
              Disables transitions, animations, and smooth scrolling. Helps with motion sensitivity and on lower-end hardware.
            </div>
            <div class="space-y-2" role="radiogroup" aria-label="Reduce motion">
              <label
                v-for="opt in reduceMotionOptions"
                :key="opt.value"
                class="flex items-start gap-2.5 px-3 py-2 rounded-md border border-admin-border cursor-pointer transition-colors hover:border-admin-accent hover:bg-admin-accent-soft"
                :class="{ 'border-admin-accent bg-admin-accent-soft': reduceMotion === opt.value }"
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
                  <div class="text-sm text-admin-fg" :class="{ 'text-admin-accent font-medium': reduceMotion === opt.value }">{{ opt.label }}</div>
                  <div class="text-xs text-admin-muted mt-0.5">{{ opt.desc }}</div>
                </div>
              </label>
            </div>
          </div>
        </div>

        <div>
          <h3 class="text-[11px] font-semibold text-admin-muted uppercase tracking-wider mb-3">Keyboard</h3>
          <div class="space-y-4">
            <div class="flex items-center justify-between gap-3" data-setting-id="tab-moves-focus" v-show="isSettingVisible('tab-moves-focus')">
              <div>
                <div class="text-sm text-admin-fg">Tab moves focus</div>
                <div class="text-xs text-admin-muted mt-0.5">When on, Tab leaves the editor instead of inserting an indent. Helpful for keyboard-only navigation. Use Esc + Tab as the standard alternative.</div>
              </div>
              <ToggleSwitch :model-value="tabMovesFocus" @update:model-value="setTabMovesFocus" />
            </div>
          </div>
        </div>
      </div>

      <!-- Editor tab -->
      <div v-if="activeTab === 'editor'" class="space-y-6">
        <div>
          <h3 class="text-[11px] font-semibold text-admin-muted uppercase tracking-wider mb-3">Code Editor</h3>
          <div class="space-y-4">
            <div class="flex items-center justify-between" data-setting-id="word-wrap" v-show="isSettingVisible('word-wrap')">
              <div>
                <div class="text-sm text-admin-fg">Word wrap</div>
                <div class="text-xs text-admin-muted mt-0.5">Wrap long lines instead of horizontal scroll.</div>
              </div>
              <ToggleSwitch :model-value="wordWrap" @update:model-value="setWordWrap" />
            </div>
            <div class="flex items-center justify-between" data-setting-id="line-numbers" v-show="isSettingVisible('line-numbers')">
              <div>
                <div class="text-sm text-admin-fg">Line numbers</div>
                <div class="text-xs text-admin-muted mt-0.5">Show the line-number gutter on the left of the editor.</div>
              </div>
              <ToggleSwitch :model-value="lineNumbersOn" @update:model-value="setLineNumbersOn" />
            </div>
            <div class="flex items-center justify-between gap-3" data-setting-id="tab-size" v-show="isSettingVisible('tab-size')">
              <div>
                <div class="text-sm text-admin-fg">Tab size</div>
                <div class="text-xs text-admin-muted mt-0.5">Number of spaces a tab character represents and inserts.</div>
              </div>
              <div class="flex shrink-0 rounded-md border border-admin-border overflow-hidden">
                <button v-for="n in [2, 4, 8]" :key="n"
                  class="px-3.5 py-1.5 text-xs min-w-[3rem] text-center border-none cursor-pointer transition-colors"
                  :class="[
                    tabSize === n ? 'bg-admin-accent-soft text-admin-accent font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft',
                    n !== 2 ? 'border-l border-admin-border' : '',
                  ]"
                  @click="setTabSize(n)"
                >{{ n }}</button>
              </div>
            </div>
            <div class="flex items-center justify-between" data-setting-id="show-whitespace" v-show="isSettingVisible('show-whitespace')">
              <div>
                <div class="text-sm text-admin-fg">Show whitespace</div>
                <div class="text-xs text-admin-muted mt-0.5">Render spaces and tabs as faint visible characters.</div>
              </div>
              <ToggleSwitch :model-value="showWhitespace" @update:model-value="setShowWhitespace" />
            </div>
            <div class="flex items-center justify-between" data-setting-id="vim-mode" v-show="isSettingVisible('vim-mode')">
              <div>
                <div class="text-sm text-admin-fg">Vim mode</div>
                <div class="text-xs text-admin-muted mt-0.5">Modal editing with Vim keybindings (motions, operators, ex commands). Esc returns to Normal mode.</div>
              </div>
              <ToggleSwitch :model-value="vimModeOn" @update:model-value="setVimMode" />
            </div>
            <div class="flex items-center justify-between" data-setting-id="spell-check" v-show="isSettingVisible('spell-check')">
              <div>
                <div class="text-sm text-admin-fg">Spell check</div>
                <div class="text-xs text-admin-muted mt-0.5">Show browser spell-check underlines in the editor. Right-click a flagged word for suggestions.</div>
              </div>
              <ToggleSwitch :model-value="spellCheckOn" @update:model-value="setSpellCheck" />
            </div>
            <div class="flex items-center justify-between gap-3" data-setting-id="autosave-interval" v-show="isSettingVisible('autosave-interval')">
              <div>
                <div class="text-sm text-admin-fg">Local draft autosave</div>
                <div class="text-xs text-admin-muted mt-0.5">How long after the last keystroke we persist the in-progress draft to localStorage.</div>
              </div>
              <div class="flex shrink-0 rounded-md border border-admin-border overflow-hidden">
                <button v-for="opt in [{ ms: 500, label: 'Fast' }, { ms: 2000, label: 'Normal' }, { ms: 5000, label: 'Relaxed' }]"
                  :key="opt.ms"
                  class="px-3.5 py-1.5 text-xs min-w-[5rem] text-center border-none cursor-pointer transition-colors"
                  :class="[
                    autosaveInterval === opt.ms ? 'bg-admin-accent-soft text-admin-accent font-medium' : 'bg-admin-surface text-admin-muted hover:bg-admin-accent-soft',
                    opt.ms !== 500 ? 'border-l border-admin-border' : '',
                  ]"
                  @click="setAutosaveInterval(opt.ms)"
                >{{ opt.label }}</button>
              </div>
            </div>
            <div data-setting-id="font-size" v-show="isSettingVisible('font-size')">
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
          <h3 class="text-[11px] font-semibold text-admin-muted uppercase tracking-wider mb-3">Cache</h3>
          <div class="flex items-center justify-between">
            <div>
              <div class="text-sm text-admin-fg">Preview cache</div>
              <div class="text-xs text-admin-muted mt-0.5">Cached previews load instantly. Max 20 posts.</div>
            </div>
            <button
              class="px-3 py-1.5 text-xs rounded-md border border-admin-border text-admin-muted bg-admin-surface hover:bg-admin-accent-soft hover:border-red-200 hover:text-red-500 cursor-pointer transition-colors"
              @click="emit('clear-cache')"
            >Clear all</button>
          </div>
        </div>
      </div>
      </div><!-- /right content -->
    </div><!-- /flex split -->
  </EditorDialog>
</template>
